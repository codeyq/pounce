//! Apple Vision requests behind plain data types: the only `unsafe` in this crate.
//!
//! Everything runs on-device and needs no permission. Every object lives inside one call on the calling thread (or inside a `!Send` handle that
//! stays on its thread), inputs are `Picture`s, outputs are owned values in normalized top-left coordinates. Vision is not thread-affine, so
//! different threads may call these functions at the same time, and each answers what it answers alone (`BODIES`).
#![allow(unsafe_code)]
use crate::frames::Picture;
use crate::geom::Box2;
use objc2::rc::{Allocated, Retained};
use objc2::{AllocAnyThread, Message};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSIndexSet, NSNumber, NSString};
use objc2_vision::*;
use pn_base::*;
use pn_gpu::{PixelBuffer, autorelease};
use serde::{Deserialize, Serialize};
use std::ptr::NonNull;

pub(crate) mod coreml;
pub mod processor;
pub mod sounds;

/// Soft mask, 0..1 per pixel, row major.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawMask {
    pub w: u32,
    pub h: u32,
    pub v: Vec<f32>,
}
impl RawMask {
    /// The box around what is at least so much of it.
    pub fn bounds(&self, least: f32) -> Option<Box2> {
        let (w, h) = (self.w.max(1) as usize, self.h.max(1) as usize);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (y, row) in self.v.chunks(w).enumerate() {
            let Some(a) = row.iter().position(|v| *v >= least) else { continue };
            let b = row.iter().rposition(|v| *v >= least).unwrap_or(a);
            (x0, y0, x1, y1) = (x0.min(a), y0.min(y), x1.max(b + 1), y + 1);
        }
        (x1 > x0).then(|| Box2::new(x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 - x0) as f32 / w as f32, (y1 - y0) as f32 / h as f32))
    }
}
/// Outline points of a face, normalized to the picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Landmarks {
    pub confidence: f32,
    pub left_eye: Vec<[f32; 2]>,
    pub right_eye: Vec<[f32; 2]>,
    pub left_pupil: Option<[f32; 2]>,
    pub right_pupil: Option<[f32; 2]>,
    pub left_brow: Vec<[f32; 2]>,
    pub right_brow: Vec<[f32; 2]>,
    pub nose: Vec<[f32; 2]>,
    pub outer_lips: Vec<[f32; 2]>,
    pub inner_lips: Vec<[f32; 2]>,
    pub contour: Vec<[f32; 2]>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub bounds: Box2,
    pub confidence: f32,
    /// Radians.
    pub roll: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// How usable the picture of this face is, 0..1.
    pub quality: Option<f32>,
    pub landmarks: Option<Landmarks>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextLine {
    pub text: String,
    pub confidence: f32,
    pub bounds: Box2,
    /// Corners in reading order: top left, top right, bottom right, bottom left.
    pub quad: [[f32; 2]; 4],
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Instances {
    Person,
    /// Whatever stands out from the background.
    Foreground,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Accurate,
    Balanced,
    Fast,
}

// ------------------------------------------------------------------ plumbing
fn failed<T>(what: &str, e: Retained<NSError>) -> Result<T> {
    bail!("{what}: {}", e.localizedDescription())
}
/// Vision's lower-left rectangles -> top-left boxes.
fn flip(r: CGRect) -> Box2 {
    Box2 { x: r.origin.x as f32, y: (1.0 - r.origin.y - r.size.height) as f32, w: r.size.width as f32, h: r.size.height as f32 }
}
fn unflip(b: &Box2) -> CGRect {
    CGRect { origin: CGPoint { x: b.x as f64, y: 1.0 - (b.y + b.h) as f64 }, size: CGSize { width: b.w as f64, height: b.h as f64 } }
}
fn point(p: CGPoint) -> [f32; 2] {
    [p.x as f32, 1.0 - p.y as f32]
}
fn number(n: Option<Retained<NSNumber>>) -> Option<f32> {
    n.map(|n| n.as_f32())
}
fn handler(pb: &PixelBuffer) -> Retained<VNImageRequestHandler> {
    let options = NSDictionary::new();
    // SAFETY: the pixel buffer outlives the handler (both end with the calling function) and the options dictionary is empty.
    unsafe { VNImageRequestHandler::initWithCVPixelBuffer_options(VNImageRequestHandler::alloc(), pb.cf(), &options) }
}
fn perform(what: &str, pb: &PixelBuffer, r: &VNRequest) -> Result<Retained<VNImageRequestHandler>> {
    let _p = perf::scope("vision.request");
    let h = handler(pb);
    h.performRequests_error(&NSArray::from_slice(&[r])).or_else(|e| failed(what, e))?;
    Ok(h)
}
/// Vision has one network of a process for the joints of bodies and one for those of hands. Each takes pictures in some shapes (wide, upright, square), and of requests that
/// are made at the same time for pictures of different shapes some are answered in the shape of another: other joints than the picture alone has, or none (macOS 27.2: up to
/// two of three answers; `what_is_asked_beside_others_is_answered_the_same`). So each of the two looks at one picture at a time, which is how Vision works through them anyway.
/// Every other request answers the same beside everything. Whoever holds a turn waits for Vision and for nothing of ours: no lock, no command to the GPU, no task of a pool is
/// begun in it, so each turn ends and nobody can wait in a circle.
static BODIES: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
static HANDS: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn perform_in_turn(turn: &parking_lot::Mutex<()>, what: &str, pb: &PixelBuffer, r: &VNRequest) -> Result<Retained<VNImageRequestHandler>> {
    let _alone = turn.lock();
    perform(what, pb, r)
}
/// Initialized request of a class whose plain `init` is public.
fn fresh<T: Message>(a: Allocated<T>, init: unsafe fn(Allocated<T>) -> Retained<T>) -> Retained<T> {
    // SAFETY: the designated initializer of a freshly allocated request without arguments.
    unsafe { init(a) }
}
fn mask_of(pb: Retained<CVPixelBuffer>) -> Result<RawMask> {
    let p = NonNull::from(&*pb);
    // SAFETY: `pb` is a live pixel buffer that Vision has finished; a second reference is taken, the first one is released by Retained.
    let pb = unsafe { PixelBuffer::from_cf(CFRetained::retain(p)) };
    let (w, h) = (pb.width(), pb.height());
    let fmt = pb.format().to_be_bytes();
    ensure!(matches!(&fmt, b"L00f" | b"L00h" | b"L008"), "unexpected mask format '{}'", pn_gpu::fourcc_str(pb.format()));
    let v = pb.map_read(0, |d, bpr| {
        let mut v = Vec::with_capacity((w * h) as usize);
        for row in d.chunks(bpr).take(h as usize) {
            match &fmt {
                b"L00f" => v.extend(row.as_chunks::<4>().0.iter().take(w as usize).map(|c| f32::from_le_bytes(*c))),
                b"L00h" => v.extend(row.as_chunks::<2>().0.iter().take(w as usize).map(|c| half::f16::from_le_bytes(*c).to_f32())),
                _ => v.extend(row.iter().take(w as usize).map(|c| *c as f32 / 255.0)),
            }
        }
        v
    })?;
    ensure!(v.len() == (w * h) as usize, "a mask of {w} x {h} has {} pixels", v.len());
    Ok(RawMask { w, h, v })
}

// ------------------------------------------------------------------ faces and people
/// Faces with pose; landmarks and capture quality on request.
pub fn faces(p: &Picture, landmarks: bool, quality: bool) -> Result<Vec<Face>> {
    autorelease(|| {
        let pb = p.buffer()?;
        let r = fresh(VNDetectFaceRectanglesRequest::alloc(), VNDetectFaceRectanglesRequest::init);
        perform("face detection", &pb, &r)?;
        // SAFETY: results of a performed request are read on the thread that performed it.
        let Some(found) = (unsafe { r.results() }) else { return Ok(vec![]) };
        if found.is_empty() {
            return Ok(vec![]);
        }
        let mut out: Vec<Face> = found
            .iter()
            .map(|f| {
                // SAFETY: plain property reads of an immutable observation.
                unsafe {
                    Face {
                        bounds: flip(f.boundingBox()),
                        confidence: f.confidence(),
                        roll: number(f.roll()).unwrap_or(0.0),
                        yaw: number(f.yaw()).unwrap_or(0.0),
                        pitch: number(f.pitch()).unwrap_or(0.0),
                        ..Default::default()
                    }
                }
            })
            .collect();
        if landmarks {
            let l = fresh(VNDetectFaceLandmarksRequest::alloc(), VNDetectFaceLandmarksRequest::init);
            // SAFETY: the observations come from the rectangles request on the same picture.
            unsafe { l.setInputFaceObservations(Some(&found)) };
            perform("face landmarks", &pb, &l)?;
            // SAFETY: as above.
            for f in unsafe { l.results() }.iter().flat_map(|v| v.iter()) {
                // SAFETY: plain property reads.
                let (b, l) = unsafe { (flip(f.boundingBox()), f.landmarks()) };
                if let (Some(o), Some(l)) = (same_face(&mut out, &b), l) {
                    o.landmarks = Some(shape(&l));
                }
            }
        }
        if quality {
            let q = fresh(VNDetectFaceCaptureQualityRequest::alloc(), VNDetectFaceCaptureQualityRequest::init);
            // SAFETY: the observations come from the rectangles request on the same picture.
            unsafe { q.setInputFaceObservations(Some(&found)) };
            perform("face quality", &pb, &q)?;
            // SAFETY: as above.
            for f in unsafe { q.results() }.iter().flat_map(|v| v.iter()) {
                // SAFETY: plain property reads.
                let (b, k) = unsafe { (flip(f.boundingBox()), f.faceCaptureQuality()) };
                if let Some(o) = same_face(&mut out, &b) {
                    o.quality = number(k);
                }
            }
        }
        Ok(out)
    })
}
/// A picture that is looked at in parts, and then at what was found there: it is handed to the system once.
pub struct Seen {
    pb: PixelBuffer,
}
/// A face that was found in one of the parts; its place is one of the whole picture.
pub struct Found {
    pub face: Face,
    /// It was asked for in a part, not in the whole picture.
    pub part: bool,
    seen: Retained<VNFaceObservation>,
}
impl Seen {
    pub fn of(p: &Picture) -> Result<Seen> {
        Ok(Seen { pb: p.buffer()? })
    }
    /// The faces in each of these parts (shares of the picture), as the detector finds them when it is given that part alone.
    pub fn faces(&self, parts: &[Box2]) -> Result<Vec<Vec<Found>>> {
        autorelease(|| {
            let asked: Vec<Retained<VNDetectFaceRectanglesRequest>> = parts
                .iter()
                .map(|b| {
                    let r = fresh(VNDetectFaceRectanglesRequest::alloc(), VNDetectFaceRectanglesRequest::init);
                    let b = b.clamped();
                    if b != Box2::FULL {
                        // SAFETY: a normalized rectangle inside the picture, as documented.
                        unsafe { r.setRegionOfInterest(unflip(&b)) };
                    }
                    r
                })
                .collect();
            let all: Vec<&VNRequest> = asked.iter().map(|r| &***r as &VNRequest).collect();
            let _p = perf::scope("vision.request");
            handler(&self.pb).performRequests_error(&NSArray::from_slice(&all)).or_else(|e| failed("face detection", e))?;
            let mut out = vec![];
            for r in &asked {
                // SAFETY: results of a performed request are read on the thread that performed it.
                let l = unsafe { r.results() };
                out.push(l.iter().flat_map(|v| v.iter()).map(|f| {
                    // SAFETY: plain property reads of an immutable observation.
                    let (o, confidence, roll, yaw, pitch) = unsafe { (flip(f.boundingBox()), f.confidence(), number(f.roll()), number(f.yaw()), number(f.pitch())) };
                    // (boxes of faces are of the whole picture, whatever part was asked about; those of text are not)
                    let face = Face { bounds: o, confidence, roll: roll.unwrap_or(0.0), yaw: yaw.unwrap_or(0.0), pitch: pitch.unwrap_or(0.0), ..Default::default() };
                    Found { face, part: false, seen: f }
                }).collect())
            }
            Ok(out)
        })
    }
    /// People (their upper bodies) in each of these parts, with or without a face that can be seen.
    pub fn people(&self, parts: &[Box2]) -> Result<Vec<Vec<(Box2, f32)>>> {
        autorelease(|| {
            let asked: Vec<Retained<VNDetectHumanRectanglesRequest>> = parts
                .iter()
                .map(|b| {
                    let r = fresh(VNDetectHumanRectanglesRequest::alloc(), VNDetectHumanRectanglesRequest::init);
                    // SAFETY: a plain property of a request that nobody has performed yet, and a normalized rectangle inside the picture.
                    unsafe {
                        r.setUpperBodyOnly(true);
                        if b.clamped() != Box2::FULL {
                            r.setRegionOfInterest(unflip(&b.clamped()))
                        }
                    }
                    r
                })
                .collect();
            let all: Vec<&VNRequest> = asked.iter().map(|r| &***r as &VNRequest).collect();
            let _p = perf::scope("vision.request");
            handler(&self.pb).performRequests_error(&NSArray::from_slice(&all)).or_else(|e| failed("people detection", e))?;
            // SAFETY: results of performed requests and plain property reads of them, on the thread that performed them.
            Ok(asked.iter().map(|r| unsafe { r.results() }.iter().flat_map(|v| v.iter()).map(|o| unsafe { (flip(o.boundingBox()), o.confidence()) }).collect()).collect())
        })
    }
    /// The points of these faces and how usable their pictures are.
    pub fn closer(&self, found: Vec<Found>) -> Result<Vec<Face>> {
        if found.is_empty() {
            return Ok(vec![]);
        }
        autorelease(|| {
            let given: Vec<Retained<VNFaceObservation>> = found.iter().map(|f| f.seen.clone()).collect();
            let given = NSArray::from_retained_slice(&given);
            let mut out: Vec<Face> = found.into_iter().map(|f| f.face).collect();
            let l = fresh(VNDetectFaceLandmarksRequest::alloc(), VNDetectFaceLandmarksRequest::init);
            let q = fresh(VNDetectFaceCaptureQualityRequest::alloc(), VNDetectFaceCaptureQualityRequest::init);
            // SAFETY: observations of this picture, or made above in its frame of reference.
            unsafe {
                l.setInputFaceObservations(Some(&given));
                q.setInputFaceObservations(Some(&given))
            };
            perform("face landmarks", &self.pb, &l)?;
            perform("face quality", &self.pb, &q)?;
            // SAFETY: results of performed requests, read on the thread that performed them.
            let (l, q) = unsafe { (l.results(), q.results()) };
            for f in l.iter().flat_map(|v| v.iter()) {
                // SAFETY: plain property reads.
                let (b, l) = unsafe { (flip(f.boundingBox()), f.landmarks()) };
                if let (Some(o), Some(l)) = (same_face(&mut out, &b), l) {
                    o.landmarks = Some(shape(&l));
                }
            }
            for f in q.iter().flat_map(|v| v.iter()) {
                // SAFETY: plain property reads.
                let (b, k) = unsafe { (flip(f.boundingBox()), f.faceCaptureQuality()) };
                if let Some(o) = same_face(&mut out, &b) {
                    o.quality = number(k);
                }
            }
            Ok(out)
        })
    }
}
/// A face as Vision takes it that no request of it found in the whole picture.
fn given(f: &Face) -> Retained<VNFaceObservation> {
    let n = |v: f32| NSNumber::new_f32(v);
    let (roll, yaw, pitch) = (n(f.roll), n(f.yaw), n(f.pitch));
    // SAFETY: a new observation of plain values; revision 0 is "unspecified", as for boxes that no request of Vision found.
    unsafe { VNFaceObservation::faceObservationWithRequestRevision_boundingBox_roll_yaw_pitch(0, unflip(&f.bounds), Some(&roll), Some(&yaw), Some(&pitch)) }
}
/// The points of faces whose boxes (and turns) are given, not found: the landmarks request sees each face in the box that it is given.
pub fn landmarks_in(p: &Picture, faces: &[Face]) -> Result<Vec<Option<Landmarks>>> {
    if faces.is_empty() {
        return Ok(vec![]);
    }
    autorelease(|| {
        let pb = p.buffer()?;
        let given: Vec<Retained<VNFaceObservation>> = faces.iter().map(given).collect();
        let l = fresh(VNDetectFaceLandmarksRequest::alloc(), VNDetectFaceLandmarksRequest::init);
        // SAFETY: observations made above, of this picture's frame of reference.
        unsafe { l.setInputFaceObservations(Some(&NSArray::from_retained_slice(&given))) };
        perform("face landmarks", &pb, &l)?;
        let mut out: Vec<Face> = faces.iter().map(|f| Face { landmarks: None, ..f.clone() }).collect();
        // SAFETY: results of a performed request, read on the thread that performed it.
        for f in unsafe { l.results() }.iter().flat_map(|v| v.iter()) {
            // SAFETY: plain property reads.
            let (b, l) = unsafe { (flip(f.boundingBox()), f.landmarks()) };
            if let (Some(o), Some(l)) = (same_face(&mut out, &b), l) {
                o.landmarks = Some(shape(&l));
            }
        }
        Ok(out.into_iter().map(|f| f.landmarks).collect())
    })
}
/// The face a later observation is of: nothing says that results keep the order of their input.
fn same_face<'a>(v: &'a mut [Face], b: &Box2) -> Option<&'a mut Face> {
    v.iter_mut().filter(|f| f.bounds.iou(b) > 0.3).max_by(|x, y| x.bounds.iou(b).total_cmp(&y.bounds.iou(b)))
}
fn shape(l: &VNFaceLandmarks2D) -> Landmarks {
    fn points(r: Option<Retained<VNFaceLandmarkRegion2D>>) -> Vec<[f32; 2]> {
        let Some(r) = r else { return vec![] };
        // SAFETY: the buffer holds `pointCount` points and lives as long as the region, which outlives this block.
        unsafe {
            let n = r.pointCount();
            if n == 0 {
                return vec![];
            }
            let p = r.pointsInImageOfSize(CGSize { width: 1.0, height: 1.0 });
            std::slice::from_raw_parts(p.as_ptr(), n).iter().map(|p| point(*p)).collect()
        }
    }
    // SAFETY: plain property reads of an immutable observation.
    unsafe {
        Landmarks {
            confidence: l.confidence(),
            left_eye: points(l.leftEye()),
            right_eye: points(l.rightEye()),
            left_pupil: points(l.leftPupil()).first().copied(),
            right_pupil: points(l.rightPupil()).first().copied(),
            left_brow: points(l.leftEyebrow()),
            right_brow: points(l.rightEyebrow()),
            nose: points(l.nose()),
            outer_lips: points(l.outerLips()),
            inner_lips: points(l.innerLips()),
            contour: points(l.faceContour()),
        }
    }
}
/// Whole people, or upper bodies only: (box, confidence).
pub fn people(p: &Picture, upper_body: bool) -> Result<Vec<(Box2, f32)>> {
    autorelease(|| {
        let r = fresh(VNDetectHumanRectanglesRequest::alloc(), VNDetectHumanRectanglesRequest::init);
        // SAFETY: plain property write before the request is performed.
        unsafe { r.setUpperBodyOnly(upper_body) };
        perform("person detection", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads.
        Ok(unsafe { r.results() }
            .map(|v| v.iter().map(|o| unsafe { (flip(o.boundingBox()), o.confidence()) }).collect())
            .unwrap_or_default())
    })
}
/// Joints of a body, in the order of `JOINTS`: where each is, and how sure it is (0: not seen).
pub type Body = [[f32; 3]; 19];
/// Joints of a body in `Body`: from where a limb goes, and to where.
pub const LIMBS: [(usize, usize); 16] = [(0, 7), (7, 5), (7, 6), (5, 8), (8, 10), (6, 9), (9, 11), (7, 14), (14, 12), (14, 13), (12, 15), (15, 17), (13, 16), (16, 18), (5, 12), (6, 13)];
/// How everybody in a picture stands.
pub fn bodies(p: &Picture) -> Result<Vec<Body>> {
    autorelease(|| {
        let r = fresh(VNDetectHumanBodyPoseRequest::alloc(), VNDetectHumanBodyPoseRequest::init);
        perform_in_turn(&BODIES, "body poses", &p.buffer()?, &r)?;
        // SAFETY: constants of the framework.
        let names = unsafe {
            [
                VNHumanBodyPoseObservationJointNameNose,
                VNHumanBodyPoseObservationJointNameLeftEye,
                VNHumanBodyPoseObservationJointNameRightEye,
                VNHumanBodyPoseObservationJointNameLeftEar,
                VNHumanBodyPoseObservationJointNameRightEar,
                VNHumanBodyPoseObservationJointNameLeftShoulder,
                VNHumanBodyPoseObservationJointNameRightShoulder,
                VNHumanBodyPoseObservationJointNameNeck,
                VNHumanBodyPoseObservationJointNameLeftElbow,
                VNHumanBodyPoseObservationJointNameRightElbow,
                VNHumanBodyPoseObservationJointNameLeftWrist,
                VNHumanBodyPoseObservationJointNameRightWrist,
                VNHumanBodyPoseObservationJointNameLeftHip,
                VNHumanBodyPoseObservationJointNameRightHip,
                VNHumanBodyPoseObservationJointNameRoot,
                VNHumanBodyPoseObservationJointNameLeftKnee,
                VNHumanBodyPoseObservationJointNameRightKnee,
                VNHumanBodyPoseObservationJointNameLeftAnkle,
                VNHumanBodyPoseObservationJointNameRightAnkle,
            ]
        };
        // SAFETY: results of a performed request; a joint that is not there is an error, plain property reads otherwise.
        let of = |o: &VNHumanBodyPoseObservation| names.map(|n| unsafe { o.recognizedPointForJointName_error(n).ok().map(|q| (q.location(), q.confidence())) }.filter(|q| q.1 > 0.0).map_or([0.0; 3], |(q, c)| { let q = point(q); [q[0], q[1], c] }));
        // SAFETY: as above.
        Ok(unsafe { r.results() }.map(|v| v.iter().map(|o| of(&o)).collect()).unwrap_or_default())
    })
}
/// Joints of a hand, in the order of `hands`: the wrist, then of the thumb and of each finger from the hand outwards (four each): where each is, and how sure
/// it is (0: not seen).
pub type Hand = [[f32; 3]; 21];
/// The hands in a picture, the largest `most` of them (Vision's `VNDetectHumanHandPoseRequest`, at most six).
pub fn hands(p: &Picture, most: usize) -> Result<Vec<Hand>> {
    autorelease(|| {
        let r = fresh(VNDetectHumanHandPoseRequest::alloc(), VNDetectHumanHandPoseRequest::init);
        // SAFETY: plain property write before the request is performed, in the documented range (1 to 6).
        unsafe { r.setMaximumHandCount(most.clamp(1, 6)) };
        perform_in_turn(&HANDS, "hand poses", &p.buffer()?, &r)?;
        // SAFETY: constants of the framework.
        let names = unsafe {
            [
                VNHumanHandPoseObservationJointNameWrist,
                VNHumanHandPoseObservationJointNameThumbCMC,
                VNHumanHandPoseObservationJointNameThumbMP,
                VNHumanHandPoseObservationJointNameThumbIP,
                VNHumanHandPoseObservationJointNameThumbTip,
                VNHumanHandPoseObservationJointNameIndexMCP,
                VNHumanHandPoseObservationJointNameIndexPIP,
                VNHumanHandPoseObservationJointNameIndexDIP,
                VNHumanHandPoseObservationJointNameIndexTip,
                VNHumanHandPoseObservationJointNameMiddleMCP,
                VNHumanHandPoseObservationJointNameMiddlePIP,
                VNHumanHandPoseObservationJointNameMiddleDIP,
                VNHumanHandPoseObservationJointNameMiddleTip,
                VNHumanHandPoseObservationJointNameRingMCP,
                VNHumanHandPoseObservationJointNameRingPIP,
                VNHumanHandPoseObservationJointNameRingDIP,
                VNHumanHandPoseObservationJointNameRingTip,
                VNHumanHandPoseObservationJointNameLittleMCP,
                VNHumanHandPoseObservationJointNameLittlePIP,
                VNHumanHandPoseObservationJointNameLittleDIP,
                VNHumanHandPoseObservationJointNameLittleTip,
            ]
        };
        // SAFETY: results of a performed request; a joint that is not there is an error, plain property reads otherwise.
        let of = |o: &VNHumanHandPoseObservation| names.map(|n| unsafe { o.recognizedPointForJointName_error(n).ok().map(|q| (q.location(), q.confidence())) }.filter(|q| q.1 > 0.0).map_or([0.0; 3], |(q, c)| { let q = point(q); [q[0], q[1], c] }));
        // SAFETY: as above.
        Ok(unsafe { r.results() }.map(|v| v.iter().map(|o| of(&o)).collect()).unwrap_or_default())
    })
}

/// Flat things with four corners (a sheet, a picture frame, a screen), from any side: corners in reading order, and how sure it is.
pub fn rectangles(p: &Picture, smallest: f32) -> Result<Vec<([[f32; 2]; 4], f32)>> {
    autorelease(|| {
        let r = fresh(VNDetectRectanglesRequest::alloc(), VNDetectRectanglesRequest::init);
        // SAFETY: plain property writes before the request is performed, in the documented ranges.
        unsafe {
            r.setMinimumAspectRatio(0.2);
            r.setMaximumAspectRatio(1.0);
            r.setQuadratureTolerance(40.0);
            r.setMinimumSize(smallest.clamp(0.01, 1.0));
            r.setMinimumConfidence(0.2);
            r.setMaximumObservations(0);
        }
        perform("rectangle detection", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads of immutable observations.
        Ok(unsafe { r.results() }
            .map(|v| v.iter().map(|o| unsafe { ([o.topLeft(), o.topRight(), o.bottomRight(), o.bottomLeft()].map(point), o.confidence()) }).collect())
            .unwrap_or_default())
    })
}

// ------------------------------------------------------------------ masks
/// Vision gets ready when people are first cut out, and falls when two threads have it do so at the same time (macOS 27.2: up to one process in eight). Whoever comes first is
/// alone; from then on nobody waits.
fn first_alone<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static ALONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let ready = || READY.load(std::sync::atomic::Ordering::Acquire);
    let alone = (!ready()).then(|| ALONE.lock());
    if ready() {
        drop(alone);
        return f();
    }
    let r = f();
    READY.store(r.is_ok(), std::sync::atomic::Ordering::Release);
    r
}
/// All people in a picture as one soft mask. The request is stateful: feeding consecutive frames to the same segmenter steadies the mask.
pub struct PersonSegmenter {
    r: Retained<VNGeneratePersonSegmentationRequest>,
    h: Retained<VNSequenceRequestHandler>,
}
impl PersonSegmenter {
    pub fn new(level: Level) -> PersonSegmenter {
        let r = fresh(VNGeneratePersonSegmentationRequest::alloc(), VNGeneratePersonSegmentationRequest::init);
        let q = match level {
            Level::Accurate => VNGeneratePersonSegmentationRequestQualityLevel::Accurate,
            Level::Balanced => VNGeneratePersonSegmentationRequestQualityLevel::Balanced,
            Level::Fast => VNGeneratePersonSegmentationRequestQualityLevel::Fast,
        };
        // SAFETY: plain property writes before the request is performed; L00f is a documented output format.
        unsafe {
            r.setQualityLevel(q);
            r.setOutputPixelFormat(pn_gpu::fourcc(b"L00f"));
        }
        PersonSegmenter { r, h: fresh(VNSequenceRequestHandler::alloc(), VNSequenceRequestHandler::init) }
    }
    pub fn next(&mut self, p: &Picture) -> Result<RawMask> {
        autorelease(|| {
            let _p = perf::scope("vision.request");
            let pb = p.buffer()?;
            let r: &VNRequest = &self.r;
            // SAFETY: the handler and the request stay on this thread (the type is !Send); the buffer outlives the call.
            first_alone(|| unsafe { self.h.performRequests_onCVPixelBuffer_error(&NSArray::from_slice(&[r]), pb.cf()) }
                .or_else(|e| failed("person segmentation", e)))?;
            // SAFETY: results of a performed request.
            let o = unsafe { self.r.results() }.and_then(|v| v.firstObject()).context("person segmentation returned nothing")?;
            // SAFETY: plain property read; the buffer is retained by the result.
            mask_of(unsafe { o.pixelBuffer() })
        })
    }
}
/// One soft mask per person (at most four) or per object that stands out, in picture resolution.
pub fn instance_masks(p: &Picture, kind: Instances) -> Result<Vec<RawMask>> {
    autorelease(|| {
        let pb = p.buffer()?;
        let (h, found) = match kind {
            Instances::Person => {
                let r = fresh(VNGeneratePersonInstanceMaskRequest::alloc(), VNGeneratePersonInstanceMaskRequest::init);
                let h = perform("person masks", &pb, &r)?;
                // SAFETY: results of a performed request.
                (h, unsafe { r.results() })
            }
            Instances::Foreground => {
                let r = fresh(VNGenerateForegroundInstanceMaskRequest::alloc(), VNGenerateForegroundInstanceMaskRequest::init);
                let h = perform("foreground masks", &pb, &r)?;
                // SAFETY: as above.
                (h, unsafe { r.results() })
            }
        };
        let Some(o) = found.and_then(|v| v.firstObject()) else { return Ok(vec![]) };
        // SAFETY: plain property read.
        let all = unsafe { o.allInstances() };
        let mut out = vec![];
        let mut i = all.firstIndex();
        while i != usize::MAX && i != objc2_foundation::NSNotFound as usize && out.len() < 32 {
            let one = NSIndexSet::indexSetWithIndex(i);
            // SAFETY: the index comes from `allInstances` and the handler analysed this very picture.
            let m = unsafe { o.generateScaledMaskForImageForInstances_fromRequestHandler_error(&one, &h) }
                .or_else(|e| failed("instance mask", e))?;
            out.push(mask_of(m)?);
            i = all.indexGreaterThanIndex(i);
        }
        Ok(out)
    })
}
/// Where people would look first: a small heat map (0..1) and boxes around the salient parts with their confidence.
pub fn saliency(p: &Picture) -> Result<(RawMask, Vec<(Box2, f32)>)> {
    autorelease(|| {
        let r = fresh(VNGenerateAttentionBasedSaliencyImageRequest::alloc(), VNGenerateAttentionBasedSaliencyImageRequest::init);
        perform("saliency", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads.
        let o = unsafe { r.results() }.and_then(|v| v.firstObject()).context("saliency returned nothing")?;
        let boxes = unsafe { o.salientObjects() }
            .map(|v| v.iter().map(|b| unsafe { (flip(b.boundingBox()), b.confidence()) }).collect())
            .unwrap_or_default();
        // SAFETY: plain property read; the buffer is retained by the result.
        Ok((mask_of(unsafe { o.pixelBuffer() })?, boxes))
    })
}

// ------------------------------------------------------------------ descriptions
/// Descriptor of what the picture shows; similar pictures have close descriptors (see `search`).
pub fn feature_print(p: &Picture) -> Result<Vec<f32>> {
    autorelease(|| {
        let r = fresh(VNGenerateImageFeaturePrintRequest::alloc(), VNGenerateImageFeaturePrintRequest::init);
        // SAFETY: plain property write; the whole picture counts, whatever its aspect.
        unsafe { r.setImageCropAndScaleOption(VNImageCropAndScaleOption::ScaleFill) };
        perform("feature print", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads.
        let o = unsafe { r.results() }.and_then(|v| v.firstObject()).context("feature print returned nothing")?;
        let (kind, n, data) = unsafe { (o.elementType(), o.elementCount(), o.data()) };
        ensure!(kind == VNElementType::Float, "unexpected feature print element type");
        let v: Vec<f32> = data.to_vec().as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        ensure!(v.len() == n && v.iter().all(|x| x.is_finite()), "damaged feature print");
        Ok(v)
    })
}
/// Content labels with confidence, best first, at least `min` confident.
pub fn labels(p: &Picture, min: f32) -> Result<Vec<(String, f32)>> {
    labels_in(p, min, &Box2::FULL)
}
/// The same of a part of the picture.
pub fn labels_in(p: &Picture, min: f32, part: &Box2) -> Result<Vec<(String, f32)>> {
    autorelease(|| {
        let r = fresh(VNClassifyImageRequest::alloc(), VNClassifyImageRequest::init);
        let b = part.clamped();
        ensure!(b.w > 0.0 && b.h > 0.0, "the part of the picture is empty");
        if b != Box2::FULL {
            // SAFETY: a normalized rectangle inside the picture, as documented.
            unsafe { r.setRegionOfInterest(unflip(&b)) };
        }
        perform("classification", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads.
        let mut v: Vec<(String, f32)> = unsafe { r.results() }
            .map(|v| v.iter().map(|o| unsafe { (o.identifier().to_string(), o.confidence()) }).filter(|o| o.1 >= min).collect())
            .unwrap_or_default();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        Ok(v)
    })
}
/// Every word that `labels` can say.
pub fn known_labels() -> Result<Vec<String>> {
    autorelease(|| {
        let r = fresh(VNClassifyImageRequest::alloc(), VNClassifyImageRequest::init);
        // SAFETY: a plain query of a request that was made here.
        let v = unsafe { r.supportedIdentifiersAndReturnError() }.map_err(|e| anyhow!("the words of the classifier: {}", e.localizedDescription()))?;
        Ok(v.iter().map(|s| s.to_string()).collect())
    })
}
/// (overall -1..1, true for screenshots, receipts and other utility pictures)
pub fn aesthetics(p: &Picture) -> Result<(f32, bool)> {
    autorelease(|| {
        let r = fresh(VNCalculateImageAestheticsScoresRequest::alloc(), VNCalculateImageAestheticsScoresRequest::init);
        perform("aesthetics", &p.buffer()?, &r)?;
        // SAFETY: results of a performed request; plain property reads.
        let o = unsafe { r.results() }.and_then(|v| v.firstObject()).context("aesthetics returned nothing")?;
        Ok(unsafe { (o.overallScore(), o.isUtility()) })
    })
}
/// Lines of text. `languages`: BCP-47 ids in order of preference, empty = automatic.
pub fn text(p: &Picture, languages: &[&str], accurate: bool, region: Option<&Box2>) -> Result<Vec<TextLine>> {
    text_from(p, languages, accurate, region, None)
}
/// The same down to letters of this height, as a share of that of the region (the system leaves out what is less than a thirty-second of it).
pub fn text_from(p: &Picture, languages: &[&str], accurate: bool, region: Option<&Box2>, least: Option<f32>) -> Result<Vec<TextLine>> {
    autorelease(|| {
        let r = fresh(VNRecognizeTextRequest::alloc(), VNRecognizeTextRequest::init);
        r.setRecognitionLevel(if accurate { VNRequestTextRecognitionLevel::Accurate } else { VNRequestTextRecognitionLevel::Fast });
        r.setUsesLanguageCorrection(accurate);
        if let Some(h) = least {
            r.setMinimumTextHeight(h)
        }
        if languages.is_empty() {
            r.setAutomaticallyDetectsLanguage(true);
        } else {
            let l: Vec<Retained<NSString>> = languages.iter().map(|l| NSString::from_str(l)).collect();
            r.setRecognitionLanguages(&NSArray::from_retained_slice(&l));
        }
        if let Some(b) = region {
            let b = b.clamped();
            ensure!(b.w > 0.0 && b.h > 0.0, "the text region is empty");
            // SAFETY: a normalized rectangle inside the picture, as documented.
            unsafe { r.setRegionOfInterest(unflip(&b)) };
        }
        perform("text recognition", &p.buffer()?, &r)?;
        // boxes are relative to the region of interest
        let place = |q: [f32; 2]| match region {
            Some(b) => {
                let b = b.clamped();
                [b.x + q[0] * b.w, b.y + q[1] * b.h]
            }
            None => q,
        };
        let mut out = vec![];
        for o in r.results().iter().flat_map(|v| v.iter()) {
            let Some(best) = o.topCandidates(1).firstObject() else { continue };
            // SAFETY: plain property reads of an immutable observation.
            let quad = unsafe { [o.topLeft(), o.topRight(), o.bottomRight(), o.bottomLeft()] }.map(|c| place(point(c)));
            let (x0, y0) = quad.iter().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p[0]), a.1.min(p[1])));
            let (x1, y1) = quad.iter().fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p[0]), a.1.max(p[1])));
            out.push(TextLine {
                text: best.string().to_string(),
                confidence: best.confidence(),
                bounds: Box2::new(x0, y0, x1 - x0, y1 - y0),
                quad,
            });
        }
        Ok(out)
    })
}

// ------------------------------------------------------------------ object tracking
/// Vision's general object tracker. Stays on the thread that made it.
pub struct BoxTracker {
    r: Retained<VNTrackObjectRequest>,
    h: Retained<VNSequenceRequestHandler>,
}
impl BoxTracker {
    /// `first` shows the object inside `b`.
    pub fn new(first: &Picture, b: &Box2) -> Result<BoxTracker> {
        autorelease(|| {
            // SAFETY: a normalized rectangle; the request retains the observation.
            let r = unsafe {
                let o = VNDetectedObjectObservation::observationWithBoundingBox(unflip(b));
                VNTrackObjectRequest::initWithDetectedObjectObservation(VNTrackObjectRequest::alloc(), &o)
            };
            // SAFETY: plain property write before the request is performed.
            unsafe { r.setTrackingLevel(VNRequestTrackingLevel::Accurate) };
            let mut t = BoxTracker { r, h: fresh(VNSequenceRequestHandler::alloc(), VNSequenceRequestHandler::init) };
            // the first picture teaches the tracker what to look for
            t.next(first)?;
            Ok(t)
        })
    }
    /// Box and confidence in the next frame; None when the tracker gives up.
    pub fn next(&mut self, p: &Picture) -> Result<Option<(Box2, f32)>> {
        autorelease(|| {
            let _p = perf::scope("vision.request");
            let pb = p.buffer()?;
            let r: &VNRequest = &self.r;
            // SAFETY: handler and request stay on this thread (the type is !Send); the buffer outlives the call.
            if unsafe { self.h.performRequests_onCVPixelBuffer_error(&NSArray::from_slice(&[r]), pb.cf()) }.is_err() {
                return Ok(None);
            }
            // SAFETY: results of a performed request.
            let Some(o) = (unsafe { r.results() }).and_then(|v| v.firstObject()) else { return Ok(None) };
            let Some(o) = o.downcast_ref::<VNDetectedObjectObservation>() else { return Ok(None) };
            // SAFETY: plain property reads; feeding a tracker its own observation back continues the track, as documented.
            unsafe {
                self.r.setInputObservation(o);
                Ok(Some((flip(o.boundingBox()), o.confidence())))
            }
        })
    }
}
impl Drop for BoxTracker {
    fn drop(&mut self) {
        // SAFETY: marks the request as finished so that its tracker slot (there are few) is returned; no picture is needed for that.
        unsafe { self.r.setLastFrame(true) };
    }
}
