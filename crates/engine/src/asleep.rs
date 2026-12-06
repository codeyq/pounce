//! The Mac sleeps and wakes (plat-resilience). Before: what is not saved is on disk, nothing is in the hardware encoder, what plays or is recorded stops and is kept.
//! After: the sound is opened anew, the playhead is where it was, renders go on, the locks of shared films are looked at, for somebody may have taken one over.
use crate::Engine;
use pn_base::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The system waits half a minute for who has something to finish.
const ENCODER: Duration = Duration::from_secs(20);

impl Engine {
    /// Returns when the Mac may sleep.
    pub fn before_sleep(self: &Arc<Self>) {
        let t = Instant::now();
        self.playback.pause();
        self.source.pause();
        // (nobody looks at a Mac that sleeps, and it does not begin again by itself)
        self.live.stop(None);
        self.live_in.stop();
        // (both at once: the disk may take its time, and so may the encoder)
        let keep = || {
            let me = self.clone();
            sys::spawn("pounce.sleep", sys::Qos::UserInitiated, move || crate::health::keep(&me.doc))
        };
        let mut kept = vec![keep()];
        for (what, r) in [("voice", self.voice.busy().then(|| self.voice.stop().map(drop))), ("capture", self.capture.busy().then(|| self.capture.stop().map(drop)))] {
            match r {
                Some(Err(e)) => logw!("sleep", "the recording ({what}) was ended by the Mac's sleep: {e:#}"),
                None => continue,
                _ => {}
            }
            // what was recorded is on the timeline now: with it once more
            kept.push(keep())
        }
        if !self.exporter.rest(ENCODER) {
            loge!("sleep", "a render did not leave the encoder before the Mac sleeps")
        }
        kept.into_iter().for_each(|k| _ = k.join());
        logi!("sleep", "ready after {} ms", t.elapsed().as_millis())
    }
    /// It is awake again.
    pub fn after_sleep(self: &Arc<Self>) {
        logi!("sleep", "awake again");
        self.sound.reopen();
        pn_gpu::lost::again();
        self.frames.look_again_at_all();
        [&self.playback, &self.source].into_iter().for_each(|p| p.invalidate());
        self.exporter.wake();
        // the disk of the project may have to wake as well: nobody waits for it
        let me = self.clone();
        sys::spawn("pounce.wake", sys::Qos::Utility, move || {
            if let Some(h) = me.doc.beat() {
                logw!("sleep", "the project was taken over by {h} while this Mac slept")
            }
            me.doc.look_soon()
        });
    }
}
