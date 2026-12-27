//! Every text of the interface, in Vietnamese and English side by side, so none is forgotten in one of them.

use arrodes_core::markup::Ink;
use arrodes_core::port::TrayWords;
use arrodes_core::settings::{Deed, KeysPlace, Language};

/// The texts in one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words(pub Language);

macro_rules! words {
    ($($name:ident: $vi:literal, $en:literal;)+) => {
        impl Words {
            $(
                #[must_use]
                pub const fn $name(self) -> &'static str {
                    match self.0 {
                        Language::Vietnamese => $vi,
                        Language::English => $en,
                    }
                }
            )+

            #[cfg(test)]
            const ALL: &'static [(&'static str, &'static str, &'static str)] = &[$((stringify!($name), $vi, $en)),+];
        }
    };
}

words! {
    capture: "Chụp", "Capture";
    record_video: "Quay video", "Record video";
    take_picture: "Chụp ảnh", "Take picture";
    start_recording: "Bắt đầu quay", "Start recording";
    take_the_picture: "Chụp", "Take the picture";
    app: "Ứng dụng", "App";
    drag_a_box: "Kéo một khung", "Drag a box";
    none_open: "Không có", "None open";
    record_with: "Quay kèm", "Record with it";
    on_the_picture: "Trên ảnh", "On the picture";
    in_the_picture: "Có trong ảnh", "In the picture";
    not_in_the_picture: "Không có trong ảnh", "Not in the picture";
    delay: "Hẹn giờ", "Delay";
    none: "Không", "None";
    count_down: "Đếm 3, 2, 1", "Count 3, 2, 1";
    last_moments: "Vừa xảy ra", "Last moments";
    record: "Quay", "Record";
    stop: "Dừng", "Stop";
    pause: "Tạm dừng", "Pause";
    resume: "Quay tiếp", "Resume";
    begin: "Bắt đầu", "Start";
    cancel: "Hủy", "Cancel";
    done: "Xong", "Done";
    monitor: "Màn hình", "Screen";
    window: "Cửa sổ", "Window";
    region: "Vùng", "Region";
    all_monitors: "Tất cả màn hình", "All screens";
    pick_when_capturing: "Kéo chọn khi chụp", "Drag when capturing";
    last_region: "Vùng lần trước", "Last region";
    no_delay: "Không hẹn giờ", "No delay";
    include: "Ghi kèm", "Include";
    microphone: "Micro", "Microphone";
    system_sound: "Tiếng máy", "System sound";
    keys: "Phím bấm", "Keys";
    clicks: "Hiệu ứng click", "Click effect";
    pointer: "Con trỏ chuột", "Mouse pointer";
    webcam: "Webcam", "Webcam";
    off: "Tắt", "Off";
    recent: "Gần đây", "Recent";
    open_library: "Mở thư viện", "Open the library";
    record_steps: "Ghi từng bước", "Record steps";
    save_last_moments: "Lưu đoạn vừa xảy ra", "Save the last moments";
    pick_hint: "Kéo để chọn vùng, hoặc bấm vào một cửa sổ. Esc: hủy", "Drag a region, or click a window. Esc: cancel";
    select: "Chọn", "Select";
    line: "Đường", "Line";
    frame: "Khung", "Box";
    arrow: "Mũi tên", "Arrow";
    text: "Chữ", "Text";
    blur: "Làm mờ", "Blur";
    pick_again: "Chọn lại", "Pick again";
    copy: "Chép", "Copy";
    copied: "Đã chép", "Copied";
    undo: "Lấy lại", "Undo";
    copied_text: "Đã chép chữ", "Text copied";
    drop_changes: "Chưa lưu bản đã chỉnh. Đóng luôn?", "The changed version is not saved. Close anyway?";
    close_anyway: "Đóng", "Close";
    done_hint: "Kéo cạnh để đổi vùng. Xong là chép và lưu vào Ảnh\\Arrodes; Esc để hủy", "Pull an edge to change the region. Done copies it and saves it in Pictures\\Arrodes; Esc cancels";
    annotate: "Đánh dấu", "Annotate";
    merge: "Ghép ảnh", "Join pictures";
    add_picture: "Thêm ảnh", "Add a picture";
    number_pictures: "Đánh số ảnh", "Number the pictures";
    row: "Ngang", "Side by side";
    column: "Dọc", "Stacked";
    gap: "Khoảng cách", "Gap";
    recording: "Đang quay", "Recording";
    paused: "Đang tạm dừng", "Paused";
    hide_keys: "Ẩn phím", "Hide keys";
    keys_hidden: "Đang ẩn phím, gõ mật khẩu được", "Keys are hidden; it is safe to type a password";
    not_in_video: "Viền và thanh này không lọt vào video", "This bar and the frame are not in the video";
    trim_hint: "Kéo hai đầu để cắt", "Drag both ends to trim";
    fit_limit: "Giữ nhẹ để dễ gửi", "Keep it small enough to send";
    too_long: "Dài quá để còn đọc được chữ. Hãy cắt bớt", "Too long to stay readable. Trim it first";
    show_folder: "Mở thư mục", "Open the folder";
    record_another: "Quay video khác", "Record another video";
    keep_recording_steps: "Ghi tiếp", "Go on recording";
    with_machine: "Kèm thông tin máy", "Add details of this machine";
    copy_markdown: "Chép Markdown", "Copy as Markdown";
    no_steps: "Chưa có bước nào", "No steps yet";
    library: "Thư viện", "Library";
    everything: "Tất cả", "All";
    pictures: "Ảnh", "Pictures";
    videos: "Video", "Videos";
    steps: "Từng bước", "Steps";
    find: "Tìm theo tên", "Find by name";
    nothing_found: "Không có ảnh hay video nào khớp", "Nothing matches";
    discard: "Bỏ vào thùng rác", "Move to the bin";
    settings: "Cài đặt", "Settings";
    hotkeys: "Phím tắt", "Hotkeys";
    hotkey_taken: "Trùng với một app khác, bấm để đổi", "Used by another app; click to change";
    limit_of_fit: "Dung lượng tối đa khi giữ nhẹ", "Largest size when kept small";
    limit_hint: "File xuất ra luôn nhỏ hơn mức này", "Exported files stay under it";
    frames_per_second: "Số hình mỗi giây", "Frames a second";
    keys_place: "Chỗ hiện phím", "Where keys show";
    bottom_center: "Dưới, giữa", "Bottom, centre";
    bottom_left: "Dưới, trái", "Bottom, left";
    bottom_right: "Dưới, phải", "Bottom, right";
    picture_folder: "Thư mục ảnh", "Pictures folder";
    video_folder: "Thư mục video", "Videos folder";
    file_name: "Tên file", "File name";
    name_time: "Ngày giờ", "Date and time";
    name_window: "Tên cửa sổ + giờ", "Window name + time";
    throw_away: "Tự xóa file cũ", "Delete old files";
    throw_away_hint: "Chỉ xóa file do Arrodes tạo, và nằm trong thùng rác", "Only files made by Arrodes; they go to the bin";
    never: "Không bao giờ", "Never";
    follow_system: "Theo Windows", "As Windows";
    sounds: "Âm báo khi chụp và quay", "Sounds when capturing and recording";
    sounds_hint: "Không lọt vào video", "They are not in the video";
    open_at_login: "Mở cùng Windows", "Start with Windows";
    open_at_login_hint: "Nằm sẵn dưới khay", "Waits in the tray";
    quick_card: "Thẻ nhanh sau khi chụp", "Card after a capture";
    until_closed: "Tới khi đóng", "Until closed";
    applies_at_once: "Đổi là có tác dụng ngay", "Changes work at once";
    click_hotkey: "Bấm vào phím tắt rồi gõ tổ hợp mới", "Click a hotkey, then press the new keys";
    recording_and_export: "Quay và xuất", "Recording and export";
    files: "Lưu file", "Files";
    general: "Chung", "General";
    press_new_keys: "Gõ phím mới…", "Press the new keys…";
    language: "Ngôn ngữ", "Language";
    appearance: "Giao diện", "Appearance";
    dark: "Tối", "Dark";
    light: "Sáng", "Light";
    open_arrodes: "Mở Arrodes", "Open Arrodes";
    quit: "Thoát", "Quit";
    video_ready: "Video đã xuất xong", "The video is ready";
    steps_saved: "Đã lưu các bước", "Steps saved";
    disk_is_full: "Ổ đĩa sắp đầy nên không quay được. Hãy xóa bớt file rồi thử lại", "The disk is almost full, so nothing can be recorded. Make room and try again";
    stopped_for_disk: "Ổ đĩa sắp đầy nên đã dừng quay. Phần đã quay vẫn được giữ", "The disk is almost full, so the recording was ended. What was recorded is kept";
    too_slow: "Máy không kịp, video bị giật", "This machine is too slow; pictures are missing";
    app_is_hidden: "App đang thu nhỏ, video giữ hình cuối", "The app is minimised; the video holds its last picture";
    disk_is_scarce: "Ổ đĩa sắp đầy", "The disk is almost full";
    recording_ended: "Quay đã tự dừng, phần đã quay vẫn được giữ", "The recording ended by itself; what was recorded is kept";
    failed: "Không làm được", "That did not work";
    get_ready: "Chuẩn bị quay", "Get ready";
    keys_short: "Phím", "Keys";
    clicks_short: "Click", "Clicks";
    stop_countdown: "Dừng đếm", "Stop the count";
    remove_picture: "Bỏ ảnh này", "Remove this picture";
    gap_none: "Không", "None";
    gap_medium: "Vừa", "Medium";
    gap_wide: "Rộng", "Wide";
    show_more: "Hiện thêm", "Show more";
    long_gif: "GIF dài sẽ mất nhiều thời gian và rất nặng. Nên cắt ngắn trước", "A long GIF takes long to make and gets very large. Trim it first";
    drag_to_order: "Kéo ảnh để đổi thứ tự", "Drag a picture to change the order";
    pointer_short: "Con trỏ", "Pointer";
    undo_key: "Hoàn tác (Ctrl Z)", "Undo (Ctrl Z)";
    redo_key: "Làm lại (Ctrl Y)", "Redo (Ctrl Y)";
    cancel_key: "Hủy (Esc)", "Cancel (Esc)";
    drag_or_paste: "Kéo ảnh thả vào chat", "Drag it into a chat";
    in_videos: "Nằm trong thư mục Video", "In the Videos folder";
    join: "Ghép", "Join";
    copied_and_saved: "Đã chép và lưu", "Copied and saved";
    hide_this: "Ẩn thẻ này", "Hide this card";
    close_card: "Đóng thẻ", "Close the card";
    watch_and_trim: "Xem và cắt", "View and trim";
    folder: "Thư mục", "Folder";
    keeping_is_off: "Đang tắt", "Turned off";
    turn_off: "Tắt đi", "Turn off";
    main_screen: "Màn chính", "Main screen";
    choose_place: "Chọn…", "Choose…";
    turn_on: "Bật lên", "Turn on";
    play: "Phát", "Play";
    does_not_fit: "Quá dài", "Too long";
    gif_detail: "Không có tiếng. Dung lượng hiện sau khi xuất", "No sound. The size shows after the export";
    video_mp4: "Video MP4", "MP4 video";
    picture_gif: "Ảnh GIF", "GIF picture";
    picture_height: "Độ phân giải", "Resolution";
    writing: "Đang xuất…", "Exporting…";
    saving_video: "Đang lưu video…", "Saving the video…";
    copy_and_save: "Chép và lưu", "Copy and save";
    unreadable_video: "Không đọc được video này. File có thể đã hỏng hoặc bị xóa", "This video cannot be read. The file may be damaged or gone";
    reading_video: "Đang đọc video…", "Reading the video…";
    today: "Hôm nay", "Today";
    yesterday: "Hôm qua", "Yesterday";
    library_hint: "Bấm để chọn, bấm đúp để mở, kéo để thả vào chat", "Click to pick, double-click to open, drag into a chat";
    nothing_found_hint: "Thử tên khác, hoặc chọn Tất cả", "Try another name, or choose All";
    pick_monitor: "Chọn khi chụp", "Pick when capturing";
    pick_window: "Chọn khi chụp", "Pick when capturing";
    front_window: "Cửa sổ đang dùng", "The window in use";
    default_microphone: "Micro mặc định", "Default microphone";
    default_speaker: "Loa mặc định", "Default speaker";
    ring: "Vòng sáng", "Bright ring";
    in_pictures: "Ảnh và video", "Pictures and videos";
    lower_left: "Góc trái", "Left corner";
    monitor_with_pointer: "Màn có chuột", "With the mouse";
    window_hint: "Bấm vào một cửa sổ. Esc: hủy", "Click a window. Esc: cancel";
    drop_marks: "Bấm Esc lần nữa để bỏ các nét đã vẽ", "Press Esc again to drop your marks";
    keep_last_moments: "Giữ đoạn vừa xảy ra", "Keep the last moments";
    still_running: "Arrodes vẫn đang chạy", "Arrodes is still running";
    no_microphone: "Không nghe được micro. Kiểm tra dây cắm và quyền dùng micro của Windows", "The microphone cannot be heard. Check the plug and the microphone permission of Windows";
    record_without_voice: "Không nghe được micro, video sẽ không có tiếng nói", "The microphone cannot be heard; the video will have no voice";
    last_not_saved: "Ảnh vừa rồi chưa lưu được", "The last picture was not saved";
    other_folder: "Chọn thư mục khác", "Choose another folder";
    still_on_clipboard: "Ảnh vẫn đã chép, dán được", "The picture is still copied and can be pasted";
    monitor_hint: "Bấm vào một màn hình. Esc: hủy", "Click a screen. Esc: cancel";
    step_words: "Mô tả bước", "What was done";
    remove_step: "Xóa bước này", "Remove this step";
    no_steps_hint: "Bấm Bắt đầu rồi thao tác trên app cần test", "Press Start, then use the app under test";
    steps_hint: "Mỗi lần bấm chuột hay phím tắt là một bước", "Every click or hotkey is a step";
    clear_steps: "Xóa hết các bước", "Remove all steps";
    save_folder: "Lưu thư mục", "Save as a folder";
    capture_detail: "Vùng, cửa sổ hoặc màn hình", "A region, a window or a screen";
}

/// A text in which something stands, in the language of the interface.
macro_rules! say {
    ($self:ident, $vi:literal, $en:literal) => {
        match $self.0 {
            Language::Vietnamese => format!($vi),
            Language::English => format!($en),
        }
    };
}

/// Texts with a number or a name in them.
impl Words {
    #[must_use]
    pub fn seconds(self, n: u64) -> String {
        say!(self, "{n} giây", "{n} s")
    }

    #[must_use]
    pub fn size(self, width: u32, height: u32) -> String {
        say!(self, "{width} × {height}", "{width} × {height}")
    }

    #[must_use]
    pub fn connected(self, n: usize) -> String {
        say!(self, "{n} màn hình", "{n} connected")
    }

    #[must_use]
    pub fn open_apps(self, n: usize) -> String {
        if n == 0 {
            return self.none_open().to_owned();
        }
        say!(self, "{n} đang mở", "{n} open")
    }

    #[must_use]
    pub fn after_days(self, n: u32) -> String {
        say!(self, "Sau {n} ngày", "After {n} days")
    }

    #[must_use]
    pub fn monitor_number(self, n: usize) -> String {
        say!(self, "Màn {n}", "Screen {n}")
    }

    #[must_use]
    pub fn press_start(self, width: u32, height: u32) -> String {
        say!(self, "{width} × {height}. Bấm Bắt đầu để quay", "{width} × {height}. Press Start to record")
    }

    #[must_use]
    pub fn press_again_to_cancel(self, keys: &str) -> String {
        say!(self, "Esc hoặc {keys} để hủy", "Esc or {keys} cancels")
    }

    #[must_use]
    pub fn how_to_quit(self, keys: &str) -> String {
        say!(
            self,
            "{keys} để chụp; bấm chuột phải vào icon cạnh đồng hồ để thoát",
            "{keys} captures; right-click its icon by the clock to quit"
        )
    }

    /// Hotkeys that another program holds.
    #[must_use]
    pub fn keys_are_taken(self, keys: &str) -> String {
        say!(
            self,
            "{keys} đang bị app khác dùng. Đổi trong Cài đặt",
            "{keys} is used by another app. Change it in Settings"
        )
    }

    #[must_use]
    pub fn copied_files(self, n: usize) -> String {
        if n == 1 {
            return self.copied().to_owned();
        }
        say!(self, "Đã chép {n} file", "Copied {n} files")
    }

    #[must_use]
    pub fn thrown_away(self, n: usize) -> String {
        if n == 1 {
            return say!(self, "Đã bỏ vào thùng rác", "Moved to the bin");
        }
        say!(self, "Đã bỏ {n} file vào thùng rác", "Moved {n} files to the bin")
    }

    #[must_use]
    pub fn keys_changed(self, keys: &str, deed: Deed) -> String {
        let name = self.deed(deed);
        say!(self, "{name}: từ giờ bấm {keys}", "{name}: press {keys} from now on")
    }

    #[must_use]
    /// What is said beside the running time.
    pub fn recording_at(self, fps: u32) -> String {
        format!("{} · {fps} fps", self.recording())
    }

    #[must_use]
    pub fn rescued(self, n: usize) -> String {
        say!(self, "Đã cứu {n} video quay dở lần trước", "Rescued {n} recording(s) that were cut off last time")
    }

    pub fn saved_moments(self, n: u64) -> String {
        say!(self, "Đã lưu {n} giây vừa rồi", "The last {n} s are saved")
    }

    #[must_use]
    pub fn kept_so_far(self, n: u64) -> String {
        say!(self, "Đã giữ được {n} giây", "Kept so far: {n} s")
    }

    #[must_use]
    pub fn keeping_moments(self, n: u64) -> String {
        say!(self, "Đang giữ {n} giây gần nhất", "Keeping the last {n} s")
    }

    #[must_use]
    pub fn save_moments(self, n: u64) -> String {
        say!(self, "Lưu {n} giây vừa rồi", "Save the last {n} s")
    }

    #[must_use]
    pub fn replay_hint(self, keys: &str) -> String {
        say!(
            self,
            "Gặp lỗi mới bấm: {keys}. Đoạn cũ tự xóa",
            "Press {keys} when something goes wrong. Older parts delete themselves"
        )
    }

    #[must_use]
    pub fn kept_part(self, from: &str, to: &str, length: &str) -> String {
        say!(self, "Giữ {from} đến {to} · {length}", "Keeps {from} to {to} · {length}")
    }

    /// The size of a file, to a tenth of a megabyte.
    #[must_use]
    pub fn about_size(self, bytes: u64) -> String {
        let tenths = bytes.div_ceil(100_000);
        let (whole, tenth) = (tenths / 10, tenths % 10);
        say!(self, "Khoảng {whole},{tenth} MB", "About {whole}.{tenth} MB")
    }

    #[must_use]
    pub fn quality(self, height: u32, fps: u32) -> String {
        say!(self, "{height}p · {fps} hình/giây", "{height}p · {fps} frames a second")
    }

    #[must_use]
    pub fn too_large(self, n: u64) -> String {
        say!(self, "Lớn hơn {n} MB, có nơi sẽ không nhận", "Larger than {n} MB; some places will not take it")
    }

    #[must_use]
    pub fn fit_hint(self, n: u64) -> String {
        say!(self, "Tự chọn độ nét để dưới {n} MB", "Picks the quality that stays under {n} MB")
    }

    #[must_use]
    pub fn step_count(self, n: &str) -> String {
        say!(self, "{n} bước", "{n} steps")
    }

    #[must_use]
    pub fn chosen(self, n: usize) -> String {
        say!(self, "Đã chọn {n}", "{n} selected")
    }

    #[must_use]
    pub fn keys_belong_to(self, deed: Deed) -> String {
        let name = self.deed(deed);
        say!(self, "Phím này đang dùng cho: {name}", "These keys belong to: {name}")
    }
}

#[cfg(test)]
impl Words {
    /// The name and the text of everything that is said, in this language.
    pub fn all(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let english = self.0 == Language::English;
        Self::ALL.iter().map(move |(name, vi, en)| (*name, if english { *en } else { *vi }))
    }
}

impl Words {
    #[must_use]
    pub const fn ink(self, ink: Ink) -> &'static str {
        let (vi, en) = match ink {
            Ink::Red => ("Đỏ", "Red"),
            Ink::Amber => ("Vàng", "Amber"),
            Ink::Green => ("Xanh lá", "Green"),
            Ink::Blue => ("Xanh dương", "Blue"),
            Ink::Black => ("Đen", "Ink"),
        };
        match self.0 {
            Language::Vietnamese => vi,
            Language::English => en,
        }
    }

    #[must_use]
    pub const fn keys_where(self, place: KeysPlace) -> &'static str {
        match place {
            KeysPlace::Center => self.bottom_center(),
            KeysPlace::Left => self.bottom_left(),
            KeysPlace::Right => self.bottom_right(),
        }
    }

    /// A deed as the settings explain it.
    #[must_use]
    pub const fn deed_long(self, deed: Deed) -> &'static str {
        let (vi, en) = match deed {
            Deed::Picture | Deed::Replay => return self.deed(deed),
            Deed::Video => ("Quay, bấm lần nữa để dừng", "Record; press again to stop"),
            Deed::LastRegion => ("Chụp lại vùng lần trước", "Capture the last region again"),
            Deed::HideKeys => ("Ẩn phím khi gõ mật khẩu", "Hide keys while typing a password"),
        };
        match self.0 {
            Language::Vietnamese => vi,
            Language::English => en,
        }
    }

    #[must_use]
    pub const fn deed(self, deed: Deed) -> &'static str {
        match deed {
            Deed::Picture => self.capture(),
            Deed::Video => self.record(),
            Deed::Replay => self.save_last_moments(),
            Deed::LastRegion => self.last_region(),
            Deed::HideKeys => self.hide_keys(),
        }
    }

    #[must_use]
    pub const fn tray(self) -> TrayWords {
        TrayWords { open: self.open_arrodes(), picture: self.capture(), video: self.record(), quit: self.quit() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_text_is_empty_or_ends_with_a_full_stop() {
        for (name, vi, en) in Words::ALL {
            for text in [vi, en] {
                assert!(!text.trim().is_empty() && !text.ends_with('.'), "{name}: {text}");
            }
        }
    }

    #[test]
    fn a_size_is_never_told_too_small() {
        assert_eq!(Words(Language::English).about_size(19_010_000), "About 19.1 MB");
        assert_eq!(Words(Language::Vietnamese).about_size(4_000_000), "Khoảng 4,0 MB");
    }

    #[test]
    fn a_text_keeps_what_is_put_into_it() {
        for words in [Words(Language::English), Words(Language::Vietnamese)] {
            for text in [words.how_to_quit("K"), words.keys_are_taken("K"), words.replay_hint("K")] {
                assert!(text.contains('K'), "{text}");
            }
            for place in [KeysPlace::Left, KeysPlace::Center, KeysPlace::Right] {
                assert_ne!(words.keys_where(place), "");
            }
            assert!(Deed::ALL.iter().all(|deed| !words.deed_long(*deed).is_empty()));
            assert!(Ink::ALL.iter().all(|ink| !words.ink(*ink).is_empty()));
        }
    }
}
