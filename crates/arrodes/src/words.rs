//! Every text of the interface, in Vietnamese and English side by side, so none is forgotten in one of them.

use arrodes_core::port::TrayWords;
use arrodes_core::settings::{Deed, Language};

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
    record: "Quay", "Record";
    stop: "Dừng", "Stop";
    pause: "Tạm dừng", "Pause";
    resume: "Quay tiếp", "Resume";
    begin: "Bắt đầu", "Start";
    cancel: "Hủy", "Cancel";
    done: "Xong", "Done";
    close: "Đóng", "Close";
    minimize: "Thu xuống khay", "Hide to the tray";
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
    on: "Bật", "On";
    recent: "Gần đây", "Recent";
    open_library: "Mở thư viện", "Open the library";
    record_steps: "Ghi từng bước", "Record steps";
    save_last_moments: "Lưu đoạn vừa xảy ra", "Save the last moments";
    pick_hint: "Kéo để chọn vùng, hoặc bấm vào khung đang sáng", "Drag a region, or click the lit frame";
    select: "Chọn", "Select";
    line: "Đường", "Line";
    frame: "Khung", "Box";
    arrow: "Mũi tên", "Arrow";
    text: "Chữ", "Text";
    blur: "Làm mờ", "Blur";
    undo: "Hoàn tác", "Undo";
    redo: "Làm lại", "Redo";
    pick_again: "Chọn lại", "Pick again";
    save: "Lưu", "Save";
    copy: "Chép", "Copy";
    copied: "Đã chép", "Copied";
    copied_follows: "Đã chép. Vẽ thêm thì bản chép tự cập nhật, Ctrl + V là dán", "Copied. New marks are copied too; press Ctrl + V to paste";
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
    show_keys: "Hiện phím", "Show keys";
    keys_hidden: "Đang ẩn phím, gõ mật khẩu được", "Keys are hidden; it is safe to type a password";
    not_in_video: "Viền và thanh này không lọt vào video", "This bar and the frame are not in the video";
    trim_hint: "Kéo hai đầu để cắt", "Drag both ends to trim";
    fit_limit: "Vừa Discord", "Fit Discord";
    too_large: "Quá giới hạn, Discord sẽ từ chối", "Over the limit; Discord will refuse it";
    too_long: "Dài quá để còn đọc được chữ. Hãy cắt bớt", "Too long to stay readable. Trim it first";
    show_folder: "Mở thư mục", "Open the folder";
    record_another: "Quay video khác", "Record another video";
    keep_recording_steps: "Ghi tiếp", "Go on recording";
    with_machine: "Kèm thông tin máy", "Add details of this machine";
    copy_markdown: "Chép Markdown", "Copy as Markdown";
    no_steps: "Chưa có bước nào. Bấm Ghi tiếp rồi thao tác trên app cần test", "No steps yet. Press Go on recording, then use the app under test";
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
    limit_of_fit: "Giới hạn khi bật Vừa Discord", "Limit for Fit Discord";
    limit_hint: "File xuất ra luôn nhỏ hơn mức này", "Exported files stay below this";
    frames_per_second: "Số hình mỗi giây", "Frames per second";
    without_fit: "Khi không bật Vừa Discord", "When Fit Discord is off";
    countdown: "Đếm ngược trước khi quay", "Countdown before recording";
    no_countdown: "Không đếm", "No countdown";
    keys_place: "Chỗ hiện phím", "Where keys are shown";
    bottom_center: "Dưới, giữa", "Bottom center";
    bottom_left: "Dưới, trái", "Bottom left";
    bottom_right: "Dưới, phải", "Bottom right";
    picture_folder: "Thư mục ảnh", "Picture folder";
    video_folder: "Thư mục video", "Video folder";
    file_name: "Tên file", "File name";
    name_time: "Ngày giờ", "Date and time";
    name_window: "Tên cửa sổ + giờ", "Window title and time";
    throw_away: "Tự xóa file cũ", "Delete old files";
    throw_away_hint: "Chỉ xóa file do Arrodes tạo, và nằm trong thùng rác", "Only files made by Arrodes; they go to the bin";
    never: "Không", "Never";
    follow_system: "Theo Windows", "Same as Windows";
    open_at_login: "Mở cùng Windows", "Open with Windows";
    open_at_login_hint: "Nằm sẵn dưới khay", "Starts in the tray";
    quick_card: "Thẻ nhanh sau khi chụp", "Card after a capture";
    until_closed: "Tới khi đóng", "Until closed";
    not_shown: "Không hiện", "Never shown";
    applies_at_once: "Đổi là có tác dụng ngay", "Changes apply at once";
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
    picture_saved: "Đã lưu ảnh", "Picture saved";
    video_ready: "Đã chép video, Ctrl + V để gửi", "Video copied; press Ctrl + V to send it";
    replay_saved: "Đã lưu và chép đoạn vừa xảy ra", "The last moments are saved and copied";
    replay_is_off: "Chưa bật giữ đoạn vừa xảy ra", "Keeping the last moments is off";
    steps_saved: "Đã lưu các bước", "Steps saved";
    recording_ended: "Quay đã tự dừng, phần đã quay vẫn được giữ", "The recording ended by itself; what was recorded is kept";
    failed: "Không làm được", "That did not work";
}

impl Words {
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
}
