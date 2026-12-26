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
