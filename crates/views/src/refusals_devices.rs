//! Why something about probes, cameras on a cable, capture cards and panels fails, in the words and the language of the interface.
use crate::said::Line;

pub(crate) const REFUSED: &[Line] = &[
    // calibration of a display
    ("a display is calibrated for SDR (Rec.709, Rec.2020, P3, sRGB), and the output of the project is {}: set one of them first", "A display is calibrated for SDR, and the output of the project is {0}", "显示器按 SDR 校准，而项目的输出是 {0}"),
    ("a reading is X, Y and Z in cd/m², from 0 to 30000, not {}", "A reading is X, Y and Z in cd/m², from 0 to 30000", "读数为 X、Y、Z（cd/m²），范围 0 到 30000"),
    ("the readings do not say what the display does: {} is missing (white, black, and at least three steps of red, green and blue each)", "White, black and steps of red, green and blue have to be read first", "请先读取白、黑以及红、绿、蓝各级色块"),
    ("white is measured as {} cd/m² and black as {}: is the probe on the patch?", "White and black are read alike: is the probe on the colour?", "白和黑的读数相近：校色仪是否放在色块上？"),
    ("red, green and blue are measured as the same colour: is the probe on the patch?", "Red, green and blue are read alike: is the probe on the colour?", "红、绿、蓝的读数相近：校色仪是否放在色块上？"),
    ("the readings cannot be made into a model of the display", "The readings do not fit together", "读数之间不一致"),
    ("the light in this file is relative to white (NORMALIZED_TO_Y_100), and it does not say how much light white is (LUMINANCE_XYZ_CDM2)", "The file does not say how bright white is", "文件没有说明白色的亮度"),
    ("a table without names of its columns has six: red, green, blue, X, Y, Z. This one has {}", NO_READINGS, NO_READINGS_ZH),
    ("there are no columns R, G and B (or RGB_R, RGB_G, RGB_B) with the codes of the colours", NO_READINGS, NO_READINGS_ZH),
    ("there are no columns X, Y and Z (or XYZ_X, XYZ_Y, XYZ_Z), or Y, x and y, with the light of the colours", NO_READINGS, NO_READINGS_ZH),
    ("there are no readings in this file", NO_READINGS, NO_READINGS_ZH),
    ("there are more than {} readings in this file", "The file has too many readings", "文件中的读数太多"),
    ("reading {} has no number in the column {}", "Reading {0} has no number for {1}", "第 {0} 个读数的 {1} 没有数值"),
    ("codes are counted from 0 to 1, 100, 255, 1023, 4095 or 65535", NO_WHITE, NO_WHITE_ZH),
    ("the codes go from {} to {}: without white (1, 100, 255, 1023, 4095 or 65535) it cannot be told how they are counted", NO_WHITE, NO_WHITE_ZH),
    ("the file has no reading of {}", "The file has no reading of {0}", "文件中没有 {0} 的读数"),
    ("the name of a calibration has up to 60 letters", "The name is too long", "名称过长"),
    ("no calibration is called '{}'; device(op=calibrate, action=list) says which there are", "There is no calibration {0}", "没有名为 {0} 的校准"),
    ("no calibration is called '{}'", "There is no calibration {0}", "没有名为 {0} 的校准"),
    ("a calibration is called '{}' already: without set it goes on, with overwrite=true it is begun anew", "There is a calibration {0} already", "已有名为 {0} 的校准"),
    ("{} is no calibration that this Pounce reads", "{0} is no calibration", "{0} 不是校准文件"),
    ("{} is no calibration", "{0} is no calibration", "{0} 不是校准文件"),
    ("no probe is read by Pounce itself: {}", "Pounce reads no probe by itself: type what it says, or read the file of its program", "Pounce 自己不读取校色仪：请输入读数，或读取其软件的文件"),
    ("no display is being calibrated: device(op=calibrate, action=start, name)", "No display is being calibrated", "没有正在进行的显示器校准"),
    ("{} is too large for a file of readings", "{0} is too large", "{0} 过大"),
    ("nits: with the white of {} this display has up to {} cd/m², not {}", "With this white the display has up to {1} cd/m²", "在此白点下显示器最高为 {1} cd/m²"),
    ("'{}' has no LUT yet: device(op=calibrate, action=build)", "{0} has no LUT yet", "{0} 还没有 LUT"),
    ("'{}' was made for {}, and the output of the project is {}: its colours would be wrong", "{0} was made for {1}, and the output of the project is {2}", "{0} 针对 {1} 制作，而项目的输出是 {2}"),
    ("a report is written as .pdf, .html, .csv, .tsv or .json", "A report is a .pdf, .html, .csv, .tsv or .json", "报告可存为 .pdf、.html、.csv、.tsv 或 .json"),
    ("a calibration is of the person's display: they remove it. Nothing was done", "Only you can remove a calibration", "只有你能移除校准"),
    ("the calibration '{}' is of the person's display: they change it. {}", "Only you can change the calibration {0}", "只有你能更改校准 {0}"),
    ("{} is there already; overwrite=true writes into it", "{0} is there already", "{0} 已存在"),
    ("no colour is shown", "No colour is shown", "没有显示色块"),
    ("nothing was read yet: white is missing", "White has not been read yet", "尚未读取白色"),
    // a camera on a cable
    ("a camera is connected already: end that first", CONNECTED, CONNECTED_ZH),
    ("a camera is connected already: capture op=tether action=stop ends it", CONNECTED, CONNECTED_ZH),
    ("no camera is connected: the person at this Mac connects one (capture op=tether action=start)", NONE, NONE_ZH),
    ("no camera{} is connected to this Mac{}. Switch it on, connect it with its cable, and choose the mode for computers (Sony: PC Remote; Nikon: MTP/PTP)", "No camera is connected: switch it on, connect its cable, and choose its mode for computers", "没有连接相机：请打开相机、接好线，并设为连接电脑的模式"),
    ("no camera is connected", NONE, NONE_ZH),
    ("that camera is not connected", NONE, NONE_ZH),
    ("the camera is not connected any more", "The camera is not connected any more", "相机已断开"),
    ("the camera does not answer: {}", SILENT, SILENT_ZH),
    ("the camera does not answer", SILENT, SILENT_ZH),
    ("a camera is not waited for by the window", SILENT, SILENT_ZH),
    ("the camera was told to take a picture, and none came", "The camera took no photo", "相机没有拍摄"),
    ("cameras are used in the window of Pounce", "Cameras are used in the window of Pounce", "相机需在 Pounce 窗口中使用"),
    ("devices are not used here (POUNCE_DEVICES=none)", "Devices are not used here", "此处不使用设备"),
    ("this macOS cannot use cameras", "This macOS cannot use cameras", "此 macOS 无法使用相机"),
    ("the camera {} cannot be used: {}", "{0} cannot be used now", "目前无法使用 {0}"),
    ("the camera refuses to be used: {}", "The camera cannot be used now", "目前无法使用该相机"),
    ("the camera is not ready: connect it again", "The camera is not ready: connect it again", "相机尚未就绪，请重新连接"),
    ("this camera speaks an older language of Sony's (version {}), which is not supported: what it takes can come through a folder", "This camera is too old to be used from here", "该相机太旧，无法从此处使用"),
    ("{} does not show what it sees: cameras of Sony in the mode PC Remote do", "This camera has no live view here", "该相机在此没有实时取景"),
    ("this camera does not show what it sees: only Sony's in the mode PC Remote do here", "This camera has no live view here", "该相机在此没有实时取景"),
    ("the camera refuses to show what it sees: {}", "The camera has no live view now", "相机目前没有实时取景"),
    ("the camera cannot be understood", STRANGE, STRANGE_ZH),
    ("the camera gave an answer that is none", STRANGE, STRANGE_ZH),
    ("the camera sent too little ({} bytes)", STRANGE, STRANGE_ZH),
    ("the camera sent a list that is longer than its bytes", STRANGE, STRANGE_ZH),
    ("the camera sent a value of the kind {}, which is none", STRANGE, STRANGE_ZH),
    ("a form {} of a setting", STRANGE, STRANGE_ZH),
    ("the camera has no such setting", LACKS, LACKS_ZH),
    ("'{}' is no setting of a camera: {}", LACKS, LACKS_ZH),
    ("this camera does not have {}", LACKS, LACKS_ZH),
    ("{} cannot be set from here now: the camera has it in its own hands (its mode dial, its lens)", "The camera has it in its own hands now", "目前由相机自行控制"),
    ("{}: this camera takes {}, not {}", OTHER, OTHER_ZH),
    ("the camera does not take that value", OTHER, OTHER_ZH),
    ("the camera did not take {} {}", OTHER, OTHER_ZH),
    ("this camera does not focus by steps from here", "This camera does not focus by steps from here", "该相机不支持从此处逐步对焦"),
    ("this camera focuses when it takes a picture: it has no way to be told before", "This camera focuses when it takes a photo", "该相机在拍摄时对焦"),
    ("the camera found nothing to focus on", "The camera found nothing to focus on", "相机未能对焦"),
    ("this camera does not {} from here", NOT_HERE, NOT_HERE_ZH),
    ("the camera does not {} so far", NOT_HERE, NOT_HERE_ZH),
    ("the camera does not say where it focuses", NOT_HERE, NOT_HERE_ZH),
    ("the camera does not say where it can focus", NOT_HERE, NOT_HERE_ZH),
    ("the camera sent a picture that is not whole", HALF, HALF_ZH),
    ("a picture did not come whole: {} of {} bytes; what came is kept in {}", "A photo did not come whole. What came is in {2}", "有一张照片没有完整传来，已收到的部分在 {2}"),
    ("a picture did not come whole: {} of {} bytes", HALF, HALF_ZH),
    ("{} could not be written: {}; it is kept in {} and comes into the folder when it can be written", "{0} could not be written into its folder. It is kept in {2} and comes into the folder as soon as it can", "{0} 无法写入文件夹，已暂存在 {2}，能写入时会自动写入"),
    ("{} could not be written: {}; there is no room on this Mac either: it is kept in memory, and the camera keeps the others, until there is room", "{0} could not be written: there is no room on this Mac. Make room: until then it is kept in memory, and the camera keeps the others", "{0} 无法写入：本机没有空间。请腾出空间；在此之前它保留在内存中，其余照片留在相机里"),
    ("several cameras are connected to this Mac: {}. Say which one is meant (source)", "Several cameras are connected: choose one", "连接了多台相机，请选择一台"),
    ("another film is open than '{}', which the camera was connected for: {}", "The camera was connected for another project: its photos come into no album", "相机是为另一个项目连接的：照片不会进入相册"),
    ("the camera has a file of {} bytes, which is too large", HALF, HALF_ZH),
    ("the camera keeps what it takes on its card alone: set Still Image Save Destination to PC, or to both", "The camera keeps photos on its card alone: set Still Image Save Destination to PC", "相机只把照片存到卡上：请把静态影像保存位置设为电脑"),
    ("the camera refuses {}: {}", "The camera does not do that now", "相机目前无法执行此操作"),
    ("only the person at this Mac connects a camera, in the window; an agent cannot, nor ask for it. Nothing was opened", "Only you can connect a camera", "只有你能连接相机"),
    ("only the person at this Mac shows what a camera sees, in the window. Nothing was shown", "Only you can show what a camera sees", "只有你能显示相机的取景"),
    ("only the person at this Mac takes a picture, in the window; an agent cannot, nor ask for it. None was taken", "Only you can take a photo", "只有你能拍摄"),
    // capture cards, decks, batches
    ("{} is not there: capture cards are looked for first", "The input is not there: look for capture cards first", "输入不存在：请先查找采集卡"),
    ("'{}' is no input of a capture card that is known: capture(op=cards) says which are", "The input is not there: look for capture cards first", "输入不存在：请先查找采集卡"),
    ("the input is gone", "The input is not there: look for capture cards first", "输入不存在：请先查找采集卡"),
    ("{} is open in another size or rate", "{0} is open in another size or rate", "{0} 已以其他尺寸或帧率打开"),
    ("{} does not have that size at that rate", "{0} does not have that size at that rate", "{0} 不支持该尺寸和帧率"),
    ("{} gives {} pictures per second, not {}", "{0} gives {1} pictures per second", "{0} 每秒提供 {1} 帧"),
    ("a deck is behind an input of a capture card: {}", NO_DECK, NO_DECK_ZH),
    ("there is no deck behind this input", NO_DECK, NO_DECK_ZH),
    ("there is no deck behind {}", NO_DECK, NO_DECK_ZH),
    ("a deck is told {}, not {}", DECK_NO, DECK_NO_ZH),
    ("the deck does not do that: {}", DECK_NO, DECK_NO_ZH),
    ("the deck does not do that", DECK_NO, DECK_NO_ZH),
    ("the deck did not come to where it was sent", "The deck did not come to the place", "录机没有到达指定位置"),
    ("the tape did not come to the end of the place", "The tape did not come to the end of the place", "磁带没有播放到该位置的末尾"),
    ("the person at this Mac lets a deck go, in the window. Nothing was done", "Only you can drive a deck", "只有你能控制录机"),
    ("only the person at this Mac {}, in the window; an agent cannot, nor ask for it. Nothing was opened", "Only you can do that", "只有你能这样做"),
    ("a batch is being recorded already", "A batch is being recorded already", "正在批量采集"),
    ("no batch waits for a tape", "No batch waits for a tape", "没有批量采集在等待换带"),
    ("the person at this Mac puts a tape into a deck, and says so in the window. Nothing was done", "Only you can say that a tape is in", "只有你能确认磁带已放入"),
    ("another film was opened: it was not recorded", "Another project was opened: it was not recorded", "打开了其他项目，未录制"),
    ("another film was opened: what is recorded is not for that one", "Another project was opened: it was not recorded", "打开了其他项目，未录制"),
    ("the input gives pictures of {} now, and was opened for {}: look for capture cards again", "The input gives {0} now and was opened for {1}: look for capture cards again", "输入的画面变为 {0}，打开时为 {1}：请重新查找采集卡"),
    ("{} cannot be allowed: {}", "{0} cannot be allowed: {1}", "无法允许 {0}：{1}"),
    ("the folder {} cannot be read: {}", "The folder {0} cannot be read", "无法读取文件夹 {0}"),
    ("there are more than {} files in {}, or where its links lead: put the plug-in itself into the folder, with what it needs", "There are too many files in the folder or where its links lead: put the plug-in itself there, with what it needs", "文件夹或其链接指向的位置文件过多：请把插件本身及其所需文件放入文件夹"),
    ("there is more than a gigabyte in {}, or where its links lead", "There is more than a gigabyte in the folder or where its links lead", "文件夹或其链接指向的位置超过 1 GB"),
    ("{} is no file", "{0} is no file", "{0} 不是文件"),
    ("a batch has the deck: capture(op=batch, action=stop) ends it", "A batch is being recorded already", "正在批量采集"),
    ("no batch is being recorded", "No batch is being recorded", "没有正在进行的批量采集"),
    ("stopped", "Stopped", "已停止"),
    ("a batch has 1 to {} places", NO_PLACES, NO_PLACES_ZH),
    ("there is no event of pictures in this EDL", NO_PLACES, NO_PLACES_ZH),
    ("the list has no columns: Name, In, Out, Reel", NO_PLACES, NO_PLACES_ZH),
    ("the list has no columns In and Out (or Start and End)", NO_PLACES, NO_PLACES_ZH),
    ("'{}' ends before it begins", "{0} ends before it begins", "{0} 的结束早于开始"),
    ("'{}' is no time code at {}", "{0} is no time code at {1}", "{0} 在 {1} 下不是有效的时间码"),
    ("timecode: {} is no time code at {}", "{0} is no time code at {1}", "{0} 在 {1} 下不是有效的时间码"),
    ("'{}' is longer than six hours", "{0} is longer than six hours", "{0} 超过六小时"),
    ("it is no plug-in of a capture card: it has no pounce_card_plugin", "It is no plug-in of a capture card", "不是采集卡插件"),
    ("it does not speak interface {} of capture cards", "It is a plug-in for another version", "插件适用于其他版本"),
    ("it speaks interface {} of capture cards, not {}", "It is a plug-in for another version", "插件适用于其他版本"),
    ("the input cannot be opened: {}", "The input cannot be opened", "无法打开输入"),
    ("the input cannot be opened", "The input cannot be opened", "无法打开输入"),
    ("the input ended", "The input ended", "输入已结束"),
    ("the input has no pictures", CARD, CARD_ZH),
    ("it leaves out functions of the interface", CARD, CARD_ZH),
    ("a picture that is nowhere", CARD, CARD_ZH),
    ("the input has pictures of {} x {}", CARD, CARD_ZH),
    ("shared memory that is too small", CARD, CARD_ZH),
    ("no input is open", CARD, CARD_ZH),
    ("the plug-in {} is not allowed any more", "The plug-in {0} is not allowed: allow it in the settings", "插件 {0} 未被允许：请在设置中允许它"),
    ("no shared memory", CARD, CARD_ZH),
    ("plug-ins cannot be loaded here", "Plug-ins cannot be loaded here", "此处无法载入插件"),
    // panels
    ("{} speaks {}, which Pounce knows: {}", "{0} speaks {1}, which Pounce knows: nothing has to be mapped", "{0} 使用 {1}，Pounce 支持该协议，无需映射"),
    ("no device '{}' is connected, or Pounce may not look for it: {}", "{0} is not connected, or control surfaces are switched off", "{0} 未连接，或控制设备已关闭"),
    ("{} speaks a protocol of its maker that Pounce does not know: {}", "{0} speaks a protocol that Pounce does not know: learn its keys one by one", "{0} 使用 Pounce 不了解的协议：请逐个学习它的按键"),
];
const NO_READINGS: &str = "The file has no readings that are understood: R, G, B and X, Y, Z";
const NO_READINGS_ZH: &str = "文件中没有可识别的读数：需要 R、G、B 和 X、Y、Z";
const NO_WHITE: &str = "The file has no reading of white";
const NO_WHITE_ZH: &str = "文件中没有白色的读数";
const CONNECTED: &str = "A camera is connected already";
const CONNECTED_ZH: &str = "已连接一台相机";
const NONE: &str = "No camera is connected";
const NONE_ZH: &str = "没有连接相机";
const SILENT: &str = "The camera does not answer";
const SILENT_ZH: &str = "相机没有响应";
const STRANGE: &str = "The camera is not understood";
const STRANGE_ZH: &str = "无法识别该相机";
const LACKS: &str = "The camera does not have that";
const LACKS_ZH: &str = "该相机没有此项";
const OTHER: &str = "The camera does not take that value";
const OTHER_ZH: &str = "相机不接受该值";
const NOT_HERE: &str = "The camera does not do that from here";
const NOT_HERE_ZH: &str = "该相机不支持从此处执行此操作";
const HALF: &str = "A photo did not come whole";
const HALF_ZH: &str = "照片没有完整传输";
const NO_DECK: &str = "There is no deck behind this input";
const NO_DECK_ZH: &str = "该输入没有连接录机";
const DECK_NO: &str = "The deck does not do that";
const DECK_NO_ZH: &str = "录机不支持此操作";
const NO_PLACES: &str = "The list has no places: Name, In, Out, Reel";
const NO_PLACES_ZH: &str = "列表中没有位置：Name、In、Out、Reel";
const CARD: &str = "The plug-in of the card failed";
const CARD_ZH: &str = "采集卡插件出错";
