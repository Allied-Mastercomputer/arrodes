//! Every text of the interface, in Vietnamese and English side by side, so none is forgotten in one of them.

use arrodes_core::camera::Control;
use arrodes_core::library::Kind;
use arrodes_core::port::{Call, TrayLine, TrayMenus};
use arrodes_core::ring::EdgeSide;
use arrodes_core::settings::{hotkey_text, Deed, Language, Settings, SystemUse};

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
            #[allow(clippy::large_stack_arrays, reason = "it is borrowed for good, and never on the stack")]
            const ALL: &'static [(&'static str, &'static str, &'static str)] = &[$((stringify!($name), $vi, $en)),+];
        }
    };
}

words! {
    always_keep: "Luôn giữ lại những gì vừa xảy ra", "Always keep the last moments";
    keep_so_long: "Giữ bao lâu", "Keep";
    kept_from: "Lấy từ", "From";
    keys_filled: "Tô phím cuối", "Filled";
    keys_caps: "Từng phím", "Keycaps";
    keys_plate: "Chỉ chữ", "Plate";
    try_another_folder: "Chọn thư mục khác rồi lưu lại", "Choose another folder and save it again";
    picture_quality: "Chất lượng", "Quality";
    redo: "Làm lại", "Redo";
    record_or_stop: "Quay, hoặc dừng", "Record, or stop";
    record_video: "Quay video", "Record video";
    take_picture: "Chụp ảnh", "Take a picture";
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
    begin: "Bắt đầu", "Start";
    cancel: "Hủy", "Cancel";
    done: "Xong", "Done";
    monitor: "Màn hình", "Screen";
    region: "Vùng", "Region";
    all_monitors: "Tất cả màn hình", "All screens";
    last_region: "Vùng lần trước", "Last region";
    microphone: "Micro", "Microphone";
    system_sound: "Tiếng máy", "System sound";
    pointer: "Con trỏ chuột", "Mouse pointer";
    webcam: "Camera", "Camera";
    off: "Tắt", "Off";
    record_steps: "Ghi từng bước", "Record steps";
    save_last_moments: "Lưu đoạn vừa xảy ra", "Save the last moments";
    pick_hint: "Kéo một vùng, hoặc bấm vào một app. Hình đứng yên trong lúc bạn chọn", "Drag a region, or click an app. The picture stands still while you pick";
    line: "Đường", "Line";
    arrow: "Mũi tên", "Arrow";
    text: "Chữ", "Text";
    blur: "Làm mờ", "Blur";
    copy: "Chép", "Copy";
    copied: "Đã chép", "Copied";
    undo: "Lấy lại", "Undo";
    put_back: "Đã đưa lại", "Put back";
    copied_text: "Đã chép chữ. Bấm Lưu để có ảnh từng bước", "Text copied. Save it to have the pictures";
    drop_changes: "Chưa lưu bản đã chỉnh. Đóng luôn?", "The changed version is not saved. Close anyway?";
    close_anyway: "Đóng", "Close";
    annotate: "Vẽ", "Draw";
    picture_is_saved: "Đã lưu ảnh", "Picture saved";
    video_saved: "Đã lưu video", "Video saved";
    recording_rescued: "Đã cứu một bản quay", "A recording was rescued";
    recording_rescued_detail: "Arrodes bị tắt khi đang quay. Chỉ mất vài giây cuối", "Arrodes closed while recording. All but the last seconds are here";
    rescued: "Đã cứu", "Rescued";
    cut_off_by_a_crash: "bị ngắt giữa chừng", "cut off by a crash";
    add_picture: "Thêm ảnh", "Add a picture";
    number_pictures: "Đánh số ảnh", "Number the pictures";
    paused: "Đang tạm dừng", "Paused";
    hide_keys: "Ẩn phím", "Hide keys";
    trim_hint: "Kéo hai đầu để cắt", "Drag the ends to trim";
    copy_the_video: "Chép video", "Copy the video";
    while_picking: "Khi đang chọn", "While picking";
    always_keep_hint: "Khi có lỗi, lưu lại sau vẫn kịp", "When something goes wrong, save it afterwards";
    open_it: "Mở", "Open";
    open_to_edit: "còn sửa được", "open to edit";
    system_short: "Máy", "System";
    too_long: "Dài quá để còn đọc được chữ. Hãy cắt bớt", "Too long to stay readable. Trim it first";
    working_out_the_size: "Đang tính dung lượng…", "Working out the size…";
    show_folder: "Mở thư mục", "Open the folder";
    folder_is_gone: "Thư mục này không còn nữa", "The folder is not there any more";
    show_logs: "Mở thư mục log", "Open the log folder";
    record_another: "Quay video khác", "Record another";
    keep_recording_steps: "Ghi thêm", "Record more";
    with_machine: "Kèm thông tin máy", "Add details of this machine";
    copy_markdown: "Chép Markdown", "Copy as Markdown";
    no_steps: "Chưa có bước nào", "No steps yet";
    library: "Thư viện", "Library";
    everything: "Tất cả", "All";
    pictures: "Ảnh", "Pictures";
    videos: "Video", "Videos";
    steps: "Từng bước", "Steps";
    find: "Tìm theo tên", "Find by name";
    try_another_name: "Thử tên khác", "Try another name";
    no_steps_yet: "Chưa có bước nào", "No steps yet";
    no_steps_kept_hint: "Mỗi cú bấm thành một bước, có ảnh và một dòng chữ", "Every click becomes a step, with a picture and a line for each";
    no_pictures_yet: "Chưa có ảnh nào", "No pictures yet";
    no_pictures_hint: "Ảnh bạn chụp sẽ nằm ở đây", "What you take stands here";
    no_videos_yet: "Chưa có video nào", "No videos yet";
    no_videos_hint: "Video bạn quay sẽ nằm ở đây", "What you record stands here";
    look_in_all: "Tìm trong Tất cả", "Look in All";
    discard: "Bỏ vào thùng rác", "Move to the bin";
    settings: "Cài đặt", "Settings";
    hotkeys: "Phím tắt", "Shortcuts";
    hotkey_taken: "App khác đang dùng phím này. Hãy chọn phím khác", "Another program has these keys. Press others";
    limit_of_fit: "Dung lượng tối đa khi giữ nhẹ", "Largest size when kept small";
    limit_hint: "File xuất ra luôn nhỏ hơn mức này", "Exported files stay under it";
    frames_per_second: "Số hình mỗi giây", "Frames a second";
    bottom_center: "Dưới, giữa", "Bottom, centre";
    bottom_left: "Dưới, trái", "Bottom, left";
    bottom_right: "Dưới, phải", "Bottom, right";
    name_time: "Ngày giờ", "Date and time";
    a_window_name: "Tên cửa sổ", "Window name";
    name_window: "Tên cửa sổ + giờ", "Window name + time";
    throw_away: "Tự xóa file cũ", "Delete old files";
    throw_away_hint: "Chỉ xóa file do Arrodes tạo, và nằm trong thùng rác", "Only files made by Arrodes; they go to the bin";
    never: "Không bao giờ", "Never";
    follow_system: "Theo Windows", "As Windows";
    sounds: "Âm báo khi chụp và quay", "Sounds when capturing and recording";
    sounds_hint: "Không lọt vào video", "They are not in the video";
    open_at_login: "Mở cùng Windows", "Start with Windows";
    open_at_login_hint: "Nằm sẵn dưới khay, bấm phím là dùng được", "Waits in the tray, ready for its keys";
    quick_card: "Thẻ nhanh sau khi chụp", "Card after a capture";
    until_closed: "Tới khi đóng", "Until closed";
    click_hotkey: "Bấm vào phím của một dòng rồi gõ phím mới. Esc giữ như cũ, Delete là bỏ phím", "Click the keys of a line, then press new ones. Esc leaves them as they were, Delete takes them away";
    recording: "Quay", "Recording";
    shown_in_the_video: "Hiện trong video", "Shown in the video";
    drawing_and_files: "Nét vẽ và dung lượng", "Marks and file size";
    pressed_keys: "Phím bấm", "Pressed keys";
    count_before: "Đếm ngược", "Count down";
    count_before_hint: "Có thời gian chuẩn bị sau khi bấm Bắt đầu", "Time to get ready after Start";
    on: "Bật", "On";
    light_or_dark: "Sáng hay tối", "Light or dark";
    appearance_hint: "Theo Windows thì đổi theo ngày, nếu Windows có đổi", "As Windows changes with the day, if Windows does";
    theme: "Bộ màu", "Theme";
    look_of_the_app: "Giao diện", "Look";
    mirror: "Lật gương", "Mirror";
    in_any_app: "Từ mọi app", "From any app";
    as_at_first: "Như ban đầu", "As at first";
    file_names: "Tên file", "Names";
    video: "Video", "Video";
    show_files: "Hiện", "Show";
    by_itself: "Tự động", "By itself";
    tracks_go_hint: "Không cần dọn tay nữa", "Nothing has to be cleaned by hand";
    files: "Lưu file", "Files";
    general: "Chung", "General";
    press_new_keys: "Gõ phím mới", "Press the keys now";
    keys_unfit: "Giữ thêm Ctrl, Alt hoặc Win, hoặc dùng F1 đến F24, Print Screen hay phím nhạc. Với Fn, app nhận phím mà nó tạo ra", "Hold Ctrl, Alt or Win as well, or use F1 to F24, Print Screen or a media key. With Fn, the app takes the key it turns into";
    print_screen_is_held: "Chưa có tác dụng: Windows đang giữ phím này", "Does nothing yet: Windows has this key";
    system_has_print_screen: "Windows giữ Print Screen cho công cụ chụp của nó. Arrodes đổi được thiết lập đó cho bạn", "Windows keeps Print Screen for its own snipping tool. Arrodes can change that setting for you";
    take_print_screen: "Dùng ở đây", "Use it here";
    print_screen_is_ours: "Print Screen giờ mở Arrodes. Windows lấy lại phím khi bạn bỏ phím tắt này", "Print Screen opens Arrodes now. Windows gets it back when you remove the shortcut";
    give_print_screen: "Trả lại", "Give it back";
    back_to_the_whole: "Về cả video", "Back to the whole video";
    sound_keeps_pitch: "Tiếng vẫn đúng giọng", "The sound keeps its pitch";
    part_of_the_video: "Đoạn video", "Part of the video";
    use_for_the_whole: "Dùng cho cả video", "Use for the whole video";
    no_camera_here: "Bỏ camera ở đoạn này", "No camera here";
    show_it_again: "Hiện lại", "Show it again";
    camera_in_this_block: "Camera ở đoạn này", "Camera in this block";
    drag_over_what_is_private: "Kéo khung trên ảnh che lên chỗ không ai nên thấy", "Drag the frame in the picture over what nobody should see";
    stands_still: "Khung đứng yên, không đi theo thứ chuyển động bên dưới", "It stands still and does not follow what moves under it";
    drag_the_text: "Kéo chữ trên ảnh tới chỗ cần", "Drag the text in the picture to its place";
    remove_this_text: "Bỏ chữ này", "Remove this text";
    the_mouse: "Con chuột", "The mouse";
    one_place: "Một chỗ", "One place";
    follows: "Đi theo", "Follows";
    smoothness: "Độ mượt", "Smoothness";
    background: "Nền", "Background";
    fills_the_video: "Hình phủ kín video, như lúc quay", "The picture fills the video, as it was recorded";
    padding: "Khoảng cách viền", "Padding";
    rounded_corners: "Bo góc", "Rounded corners";
    smaller_while_near: "Nhỏ lại khi phóng to", "Smaller while zoomed in";
    a_block_can_differ: "Cho cả video. Từng khối trên dòng thời gian có thể khác", "For the whole video. A block on the timeline can differ";
    no_sound: "Không có tiếng", "No sound";
    no_sound_hint: "Video này không có tiếng", "This video was recorded without it";
    mouse_and_keys: "Chuột và phím", "Mouse and keys";
    split_here: "Tách", "Split";
    mark_it: "Đánh dấu", "Mark";
    to_the_start: "Về đầu", "To the start";
    to_the_end: "Về cuối", "To the end";
    earlier: "Đoạn trước", "Earlier";
    later: "Đoạn sau", "Later";
    longer_stretch: "Xem đoạn dài hơn", "Longer stretch of time";
    shorter_stretch: "Xem đoạn ngắn hơn", "Shorter stretch of time";
    closer_at_clicks: "Phóng to ở những chỗ chuột đã bấm", "Come closer wherever the mouse clicked";
    moment_shown: "Thời điểm đang xem", "Moment shown";
    file: "File", "File";
    open_a_video: "Mở video", "Open";
    save_a_copy: "Lưu bản sao", "Save a copy";
    reading_the_video: "Đang đọc video", "Reading the video";
    never_changed: "Đã lưu. Video gốc không bao giờ bị đổi", "Saved. The video itself is never changed";
    language: "Ngôn ngữ", "Language";
    appearance: "Độ sáng", "Shade";
    dark: "Tối", "Dark";
    light: "Sáng", "Light";
    quit: "Thoát", "Quit";
    steps_saved: "Đã lưu các bước", "Steps saved";
    disk_is_full: "Ổ đĩa sắp đầy nên không quay được. Hãy xóa bớt file rồi thử lại", "The disk is almost full, so nothing can be recorded. Make room and try again";
    stopped_for_disk: "Ổ đĩa sắp đầy nên đã dừng quay. Phần đã quay vẫn được giữ", "The disk is almost full, so the recording was ended. What was recorded is kept";
    too_slow: "Máy này chạy không kịp", "This computer is too slow";
    keys_not_heard: "App này không cho đọc phím và chuột", "Keys and clicks here cannot be shown";
    app_is_hidden: "App đang thu nhỏ, video giữ hình cuối", "The app is minimised; the video holds its last picture";
    disk_is_scarce: "Ổ đĩa sắp đầy", "The disk is nearly full";
    recording_ended: "Quay đã tự dừng, phần đã quay vẫn được giữ", "The recording ended by itself; what was recorded is kept";
    failed: "Không làm được", "That did not work";
    keys_short: "Phím", "Keys";
    clicks_short: "Click", "Clicks";
    stop_countdown: "Dừng đếm", "Stop the count";
    show_more: "Hiện thêm", "Show more";
    long_gif: "GIF dài thế này sẽ rất nặng. Hãy cắt còn nửa phút", "A GIF this long gets very large. Trim it to half a minute";
    chosen_for_you: "Tự chọn kích thước và số hình", "Size and frames are chosen for you";
    making_the_file: "Đang tạo file", "Making the file";
    not_made: "Chưa tạo được", "Not made";
    all_is_safe: "Bản quay và những gì bạn đã sửa vẫn còn nguyên", "The recording and your changes are safe";
    back_to_editing: "Quay lại chỉnh sửa", "Back to editing";
    the_file: "File", "The file";
    new_picture: "Ảnh mới", "New picture";
    new_video: "Video mới", "New video";
    more_tools: "Công cụ khác", "More tools";
    other_colours: "Màu khác", "Other colours";
    other_ways_to_start: "Cách khác để bắt đầu", "Other ways to start";
    record_a_video: "Quay video", "Record a video";
    what_was_copied: "Từ ảnh đã copy", "From the clipboard";
    not_made_it: "Lỗi", "Failed";
    on_another_sheet: "Đặt lên một trang khác", "Put it on another sheet";
    close_it: "Đóng", "Close";
    close_the_others: "Đóng các file khác", "Close the others";
    close_the_saved: "Đóng các file đã lưu", "Close those that are saved";
    look_at_it: "Xem", "Look at it";
    what_was_drawn_is_lost: "Không lưu thì sẽ mất", "What is not saved is lost";
    close_without_saving: "Đóng, không lưu", "Close without saving";
    save_all: "Lưu hết", "Save all";
    another_is_exported: "Đang xuất một video khác", "Another video is being exported";
    save_as: "Lưu thành", "Save as";
    a_drawing_with_layers: "Bản vẽ còn sửa được", "Drawing that can be edited";
    save_to_edit_later: "Lưu để sửa tiếp sau", "Save to edit later";
    clear_everything: "Xóa hết", "Clear everything";
    comes_back: "Ctrl Z để lấy lại", "Ctrl Z brings it back";
    they_are_lost: "Đóng tab này thì những thay đổi này mất. Các file khác vẫn mở", "They are lost when this tab closes. The other files stay open";
    they_are_lost_alone: "Đóng tab này thì những thay đổi này mất", "They are lost when this tab closes";
    do_not_save: "Không lưu", "Do not save";
    drawings_become_part: "Hình vẽ sẽ dính vào ảnh, và không lấy lại được ảnh gốc", "The drawings become part of the picture, and the original cannot be brought back";
    write_it_over: "Ghi đè", "Write over";
    hidden_is_still_there: "File này để sửa tiếp trong Arrodes. Những gì bạn che vẫn còn trong đó và có thể mở ra. Muốn gửi đi thì dùng Lưu", "This file is for going on in Arrodes. What you hid is still in it, and can be uncovered. To send the picture, use Save";
    an_empty_sheet: "Trang trống", "An empty sheet";
    open_a_file: "Mở file", "Open a file";
    lines: "Đường", "Lines";
    alt_catches: "Giữ Alt để bắt vào đường", "Hold Alt to catch on lines";
    alt_frees: "Giữ Alt để dời tự do", "Hold Alt to move freely";
    catches_on_marks: "Bắt vào hình khác. Alt: tạm bỏ", "Catches on other marks. Alt: not now";
    moves_freely: "Dời tự do. Alt: bắt vào hình", "Moves freely. Alt: catch on marks";
    open_in_the_editor: "Mở trong trình sửa ảnh", "Open in the picture editor";
    everything_about: "Mọi thứ về hình này", "Everything about this mark";
    size_of_the_text: "Cỡ chữ", "Size of the text";
    thickness: "Độ dày", "Thickness";
    close: "Đóng", "Close";
    sign: "Dấu", "Sign";
    number: "Số", "Number";
    counting: "Đánh số", "Counting";
    this_one_is: "Số này là", "This one is";
    size_of_the_blocks: "Cỡ ô vuông", "Size of the blocks";
    strength_of_the_blur: "Độ mờ", "Strength of the blur";
    how_dark: "Phần còn lại tối tới đâu", "How dark the rest gets";
    typeface: "Phông chữ", "Font";
    usual_typeface: "Phông của app", "Usual font";
    italic: "Nghiêng", "Italic";
    at_the_left: "Trái", "Left";
    at_the_right: "Phải", "Right";
    fill_it: "Màu bên trong", "Fill";
    opacity: "Độ đậm", "Opacity";
    place_and_size: "Vị trí và kích thước", "Place and size";
    left_edge: "Cách bên trái", "From the left";
    top_edge: "Cách bên trên", "From the top";
    the_arrangement_sets_them: "Cách sắp xếp quyết định hai thứ này", "The arrangement sets them";
    arrange_freely: "Xếp tự do", "Arrange freely";
    replace_this_picture: "Thay ảnh này", "Replace this picture";
    it_keeps_its_place: "Ảnh mới giữ nguyên chỗ, lớp và những gì vẽ trên đó", "It keeps its place, its layer and the notes on it";
    a_file: "Từ file", "From a file";
    the_clipboard: "Từ ảnh đã chép", "From the clipboard";
    with_a_new_shot: "Chụp ảnh mới", "With a new shot";
    show_the_browser: "Mở trình duyệt lên", "Show the browser";
    nothing_recorded_yet: "Đồng hồ đứng yên, chưa quay gì cả", "The clock stands, and nothing is recorded yet";
    it_shows_in_a_moment: "Nội dung sẽ hiện ngay", "What it holds shows in a moment";
    catch_on_marks: "Bắt vào hình khác", "Catch on other marks";
    on_the_timeline: "Trên dòng thời gian", "On the timeline";
    move_a_block: "Dời một khối", "Move a block";
    drag_it: "Kéo nó", "Drag it";
    longer_or_shorter: "Làm dài hoặc ngắn lại", "Make it longer or shorter";
    drag_an_end: "Kéo một đầu", "Drag an end";
    hold_at_what_is_near: "Bắt vào thứ ở gần", "Hold at what is near";
    what_is_near: "Dấu, vạch đỏ, khối khác, đầu và cuối video", "Marks, the red line, other blocks, start and end of the video";
    move_freely_past: "Dời tự do, bỏ qua thứ ở gần", "Move freely, past what is near";
    held_while_dragging: "Giữ trong lúc kéo", "Held while dragging";
    see_close_marks: "Xem các dấu nằm sát nhau", "See marks that stand close together";
    press_their_number: "Bấm vào con số", "Press their number";
    one_frame: "Một hình", "One frame";
    ten_frames: "Mười hình", "Ten frames";
    drag_them: "Kéo ô này tới chỗ bạn muốn", "Drag this to where you want them";
    back_to_where_they_were: "Về chỗ cũ", "Back to where they were";
    hide_the_keys: "Ẩn phím", "Hide the keys";
    another_file: "Tạo file khác", "Make another file";
    another_folder: "Thư mục khác", "Another folder";
    show_in_the_folder: "Hiện trong thư mục", "Show in the folder";
    export_the_gif: "Xuất GIF", "Export the GIF";
    copy_the_gif: "Chép GIF", "Copy the GIF";
    done_it: "Xong", "Done";
    pointer_short: "Con trỏ", "Pointer";
    drag_or_paste: "Kéo ảnh thả vào chat", "Drag it into a chat";
    hide_this: "Ẩn thẻ này", "Hide this card";
    close_card: "Đóng thẻ", "Close the card";
    watch_and_trim: "Xem và cắt", "Watch and trim";
    folder: "Thư mục", "Folder";
    keeping_is_off: "Đang tắt", "Turned off";
    play: "Phát", "Play";
    does_not_fit: "Quá dài", "Too long";
    saving_video: "Đang lưu video…", "Saving the video…";
    unreadable_video: "Không đọc được video này. File có thể đã hỏng hoặc bị xóa", "This video cannot be read. The file may be damaged or gone";
    reading_video: "Đang đọc video…", "Reading the video…";
    today: "Hôm nay", "Today";
    yesterday: "Hôm qua", "Yesterday";
    library_hint: "Bấm để chọn, giữ Ctrl để chọn thêm, bấm đúp để mở, kéo để thả vào chat", "Click to pick, Ctrl for more, double-click to open, drag into a chat";
    default_microphone: "Micro mặc định", "Default microphone";
    default_speaker: "Loa mặc định", "Default speaker";
    window_hint: "Bấm vào một app. Hình đứng yên trong lúc bạn chọn", "Click an app. The picture stands still while you pick";
    still_running: "Arrodes vẫn đang chạy", "Arrodes is still running";
    no_microphone: "Không nghe được micro. Kiểm tra dây cắm và quyền dùng micro của Windows", "The microphone cannot be heard. Check the plug and the microphone permission of Windows";
    record_without_voice: "Không nghe được micro, video sẽ không có tiếng nói", "The microphone cannot be heard; the video will have no voice";
    last_not_saved: "Ảnh vừa rồi chưa lưu được", "The last picture was not saved";
    other_folder: "Chọn thư mục khác", "Choose another folder";
    monitor_hint: "Bấm vào một màn hình. Hình đứng yên trong lúc bạn chọn", "Click a screen. The picture stands still while you pick";
    step_words: "Mô tả bước", "What was done";
    remove_step: "Xóa bước này", "Remove this step";
    no_steps_hint: "Bấm Bắt đầu rồi thao tác trên app cần test", "Press Start, then use the app under test";
    steps_are_heard: "Đang ghi. Cứ thao tác trên app cần test", "Recording. Now use the app under test";
    steps_hint: "Mỗi lần bấm chuột hay phím tắt là một bước", "Every click or hotkey is a step";
    clear_steps: "Xóa hết các bước", "Clear all steps";
    boxed: "Khung", "Box";
    rounded: "Bo góc", "Rounded";
    filled: "Tô kín", "Filled";
    ellipse: "Tròn", "Ellipse";
    plain: "Thường", "Plain";
    bold: "Đậm", "Bold";
    curved: "Cong", "Curved";
    two_heads: "Hai đầu", "Two heads";
    pen: "Bút", "Pen";
    highlighter: "Bút dạ quang", "Highlighter";
    eraser: "Tẩy", "Eraser";
    outlined: "Có viền", "Outlined";
    with_ground: "Có nền", "Ground";
    bubble: "Bong bóng", "Bubble";
    blocks: "Ô vuông", "Blocks";
    black: "Đen", "Black";
    dim_the_rest: "Làm tối phần còn lại", "Dim the rest";
    dim_round: "Làm tối, hình tròn", "Dim, round";
    magnifier: "Kính lúp", "Magnifier";
    framed: "Có khung", "Framed";
    shadow: "Bóng đổ", "Shadow";
    choose_and_move: "Chọn và di chuyển", "Choose and move";
    move_the_view: "Di chuyển khung nhìn (Space)", "Move the view (Space)";
    shape: "Hình", "Shape";
    pen_and_eraser: "Bút, tẩy", "Pen, eraser";
    number_bubble_emoji: "Số, bong bóng, emoji", "Number, bubble, emoji";
    hide_what_is_private: "Che thông tin riêng", "Hide what is private";
    point_it_out: "Làm nổi bật", "Point it out";
    fill_a_shape: "Tô màu một hình", "Fill a shape";
    take_a_colour: "Lấy màu từ ảnh", "Take a colour from the picture";
    crop: "Cắt ảnh", "Crop";
    nothing_chosen: "Bấm vào một nét để sửa, hoặc chọn công cụ để thêm", "Press a mark to change it, or a tool to add one";
    move_region_hint: "Kéo bên trong để di chuyển vùng, kéo cạnh để đổi cỡ, hoặc chọn công cụ để vẽ", "Drag inside to move the region, an edge to resize it, or press a tool to draw";
    own_colour: "Màu tự chọn", "Own colour";
    remove: "Xóa", "Remove";
    more_about: "Thêm về nét này", "More about this mark";
    line_left: "Thẳng hàng bên trái", "In line at the left";
    line_middle: "Thẳng hàng ở giữa", "In line at the middle";
    line_right: "Thẳng hàng bên phải", "In line at the right";
    line_top: "Thẳng hàng phía trên", "In line at the top";
    line_level: "Ngang hàng ở giữa", "Level in the middle";
    line_bottom: "Thẳng hàng phía dưới", "In line at the bottom";
    spread_across: "Cách đều theo chiều ngang", "Even gaps across";
    spread_down: "Cách đều theo chiều dọc", "Even gaps down";
    one_more_of_them: "Nhân đôi các nét này", "One more of them";
    one_more_of_it: "Nhân đôi nét này", "One more of it";
    dashed_line: "Nét đứt", "Dashed line";
    in_front: "Đưa lên trên cùng", "In front of the others";
    behind: "Đưa xuống dưới cùng", "Behind the others";
    hold_fast: "Giữ cố định", "Hold fast";
    colour: "Màu", "Colour";
    strength: "Độ đậm", "Strength";
    lightness: "Độ sáng", "Lightness";
    see_through: "Trong suốt", "See-through";
    smaller: "Thu nhỏ (Ctrl và con lăn)", "Smaller (Ctrl and wheel)";
    larger: "Phóng to (Ctrl và con lăn)", "Larger (Ctrl and wheel)";
    fit: "Vừa khung", "Fit";
    grid: "Lưới", "Grid";
    rulers: "Thước", "Rulers";
    keep_on_top: "Ghim trên màn hình", "Keep on top";
    save: "Lưu", "Save";
    free: "Tự do", "Free";
    close_keep_nothing: "Đóng, không giữ gì", "Close, keep nothing";
    put_pictures_hint: "Dán Ctrl V, kéo thả file, hoặc chụp ngay", "Ctrl V, drop files, or take one now";
    picture: "Ảnh", "Picture";
    hidden_place: "Chỗ đã che", "Hidden place";
    pointed_out: "Chỗ nổi bật", "Pointed out";
    side_by_side: "Cạnh nhau", "Side by side";
    stacked: "Chồng dọc", "Stacked";
    rows_and_columns: "Hàng và cột", "Rows and columns";
    one_large_beside: "Một ảnh lớn, các ảnh khác bên cạnh", "One large, the others beside it";
    one_large_above: "Một ảnh lớn, các ảnh khác bên dưới", "One large, the others below it";
    in_steps: "Bậc thang, ảnh sau đè ảnh trước", "In steps, one over the other";
    small_in_large: "Một ảnh đầy, các ảnh nhỏ nằm trong", "One whole, the others small in it";
    free_places: "Tự do: kéo đi đâu cũng được", "Free: drag them anywhere";
    sheet: "Trang", "Sheet";
    layers: "Lớp", "Layers";
    layers_hint: "Lớp đầu tiên nằm trên cùng. Lớp đã giữ cố định thì không bị kéo nhầm", "The first lies on top. What is held fast cannot be moved by accident";
    width: "Rộng", "Width";
    height: "Cao", "Height";
    size_of_it: "Kích thước", "Size";
    this_picture: "Ảnh này", "This picture";
    arrange: "Sắp xếp", "Arrange";
    take_again: "Chụp lại", "Take again";
    take_one_more: "Chụp thêm một ảnh", "Take one more";
    turn_left: "Xoay trái", "Turn left";
    turn_right: "Xoay phải", "Turn right";
    flip_sideways: "Lật ngang", "Flip sideways";
    flip_over: "Lật dọc", "Flip upside down";
    its_own_size: "Kích thước gốc", "Its own size";
    free_hint: "Tự do: kéo, đổi cỡ và xoay tùy ý", "Free: drag, resize and turn them as you like";
    same_width: "Cùng chiều rộng", "Same width";
    same_height: "Cùng chiều cao", "Same height";
    keep_each: "Giữ nguyên", "Keep each";
    at_start: "Đầu", "Start";
    at_middle: "Giữa", "Middle";
    at_end: "Cuối", "End";
    align: "Căn", "Align";
    white: "Trắng", "White";
    ground: "Nền", "Ground";
    copied_no_file: "Đã chép. Không tạo file", "Copied. No file was made";
    picture_saved: "Đã lưu vào thư mục Ảnh", "Saved in the Pictures folder";
    camera_is_busy: "App khác đang dùng camera", "Another app is using the camera";
    camera_is_forbidden: "Windows không cho app dùng camera. Bật trong cài đặt quyền riêng tư", "The system keeps the camera from this app. Allow it in the privacy settings";
    camera_failed: "Camera không trả hình", "The camera sends no picture";
    main: "chính", "main";
    not_open: "Chưa mở", "Not open";
    region_hint: "Bấm Bắt đầu quay rồi kéo một khung trên màn hình", "Press Start recording, then drag a box on the screen";
    no_browser: "Không có trình duyệt nào quay được tab", "No browser that can share a tab";
    no_browser_hint: "Cần Chrome, Edge, Brave hoặc trình duyệt cùng loại", "Chrome, Edge, Brave or one like them is needed";
    nothing_open: "Chưa có app nào đang mở", "No app is open";
    nothing_open_hint: "Mở app cần quay, nó sẽ hiện ở đây", "Open the app you want, and it shows up here";
    all_apps: "Tất cả app", "All apps";
    whole_app: "Cả app", "Whole app";
    only_a_part: "Chỉ một phần", "Only a part";
    this_app: "App này", "This app";
    everything_heard: "Mọi âm thanh", "Everything";
    hide_the_app: "Ẩn app", "Hide the app";
    show_the_app: "Hiện app", "Show the app";
    pick_on_the_screen: "Chỉ trực tiếp trên màn hình", "Pick it on the screen";
    screens: "Màn hình", "Screens";
    apps: "App", "Apps";
    browser_tab: "Tab trình duyệt", "Browser tab";
    tab: "Tab", "Tab";
    choose_what: "Chọn thứ cần quay", "Choose what to record";
    tab_hint: "Tiếp theo, trình duyệt hỏi chọn tab nào. Chỉ bạn chọn được ở đó, không app nào chọn thay được", "Next, the browser asks which tab. Only you can choose it there: no app may do that for you";
    open_now: "Đang mở", "Open now";
    no_browser_open: "Chưa mở trình duyệt nào", "No browser is open";
    no_browser_open_hint: "Mở một trình duyệt có trang bạn muốn quay", "Open one with the page you want to record";
    go_to_the_browser: "Sang trình duyệt", "Go to the browser";
    menus_may_be_missing: "Menu của app này có thể thiếu trên bản Windows này. Muốn có menu thì quay theo vùng", "Menus of this app may be missing on this Windows. To have them, record a region instead";
    save_to: "Lưu vào", "Save to";
    ring_over_an_admin: "Bấm vào một ô, hoặc bấm ra ngoài để đóng", "Click one, or click outside to close";
    ring: "Vòng tròn", "Ring";
    the_ring: "Vòng tròn", "The ring";
    on_the_edge: "Ở mép màn hình", "On the edge";
    show_me_how: "Chỉ tôi cách dùng", "Show me how";
    in_the_ring: "Trong vòng tròn", "In the ring";
    take_out: "Bỏ ra:", "Take out";
    add: "Thêm", "Add";
    around_the_pointer: "Quanh con trỏ", "Around the pointer";
    hold_flick_let_go: "Giữ, hất, thả; hoặc bấm số", "Hold, flick, let go; or press a number";
    press_the_new_keys: "Bấm phím mới. Esc giữ phím cũ", "Press the new keys now. Esc leaves them as they are";
    hold_something_with_it: "Giữ thêm Ctrl, Alt hoặc Shift", "Hold Ctrl, Alt or Shift with it";
    it_needs_keys: "Cần có phím để gọi", "It needs keys to be called by";
    choose_the_keys: "Chọn phím", "Choose the keys";
    no_keys_from_afar: "Hệ thống này chưa chuyển phím cho app chạy nền", "This system does not pass keys to an app in the background yet";
    side_button: "Nút bên của chuột", "Side button of the mouse";
    side_button_hint: "Giữ thay cho phím", "Held in place of the keys";
    not_here_yet: "Hệ thống này chưa có", "Not on this system yet";
    edge_of_the_screen: "Ở mép màn hình", "On the edge of the screen";
    edge_hint: "Một vạch mảnh ở đó mở vòng tròn", "A thin line there opens it";
    pointing: "Trỏ vào", "Pointing";
    pressing: "Bấm vào", "Pressing";
    open_arrodes: "Mở Arrodes", "Open Arrodes";
    choose_an_app: "Chọn một ứng dụng", "Choose an app";
    moments_are_off: "Đang tắt. Mở trang của nó", "Off. Opens its page";
    picture_at_every_click: "Mỗi lần bấm một ảnh", "A picture at every click";
    record_as_before: "Quay như lần trước", "Record as before";
    nothing_recorded: "Chưa quay lần nào", "Nothing was recorded yet";
    whole_screen_short: "Cả màn hình", "Whole screen";
    the_last_one: "Cái mới nhất", "The last one";
    go_on_when_you_like: "Quay tiếp lúc nào cũng được", "Go on when you like";
    ink_goes_by_itself: "Nét vẽ tự mờ đi", "It fades by itself";
    ink_stays: "Nét vẽ ở lại đến khi xoá", "It stays until it is wiped";
    recording_goes_on: "Vẫn đang quay", "The recording goes on";
    mute_microphone: "Tắt micro", "Mute the microphone";
    hear_microphone: "Bật micro", "Hear the microphone";
    take_a_picture: "Chụp ảnh", "Take a picture";
    same_region: "Vùng như lần trước", "Same region as last time";
    record_this_app: "Quay app này", "Record this app";
    use_the_apps_below: "Dùng app bên dưới", "Use the apps below";
    clear_all: "Xóa hết", "Clear all";
    lay_it_flat: "Đặt nằm ngang", "Lay it flat";
    stand_it_upright: "Dựng đứng", "Stand it upright";
    set_up_this_bar: "Tùy chỉnh thanh này", "Set up this bar";
    upright: "Dựng đứng", "Upright";
    take_it_from_the_picture: "Lấy từ ảnh", "Take it from the picture";
    see_through_it: "Nhìn xuyên qua", "See through";
    take_away: "Bỏ đi", "Take away";
    let_go_to_add: "Thả ra để thêm ảnh", "Let go to add the pictures";
    changes_places: "Đổi chỗ với ảnh này", "Changes places with this one";
    only_pen_arrow_shape: "Chỉ bút, mũi tên và hình", "Only pen, arrow and shape";
    marks_fade: "Nét tự mờ sau 3 giây", "Marks fade after 3 seconds";
    starting_camera: "Đang mở camera", "Starting the camera";
    no_camera: "Không thấy camera nào", "No camera found";
    round: "Tròn", "Round";
    square: "Vuông", "Square";
    wide: "Ngang", "Wide";
    small_or_large: "Nhỏ hoặc lớn", "Small or large";
    mirrored: "Lật gương", "Mirrored";
    turn_camera_off: "Tắt camera", "Turn the camera off";
    try_again: "Thử lại", "Try again";
    stops_when_covered: "App này ngừng vẽ khi bị che", "This app stops drawing when it is covered";
    out_of_sight: "Đã ẩn, vẫn đang quay", "Out of sight, and still recorded";
    only_this_in_video: "Chỉ phần này có trong video", "Only this part is in the video";
    whole_app_in_video: "Cả app có trong video", "The whole app is in the video";
    recorded_app: "App đang quay", "The app that is recorded";
    draw_on_the_screen: "Vẽ lên màn hình", "Draw on the screen";
    camera_short: "Camera", "Camera";
    halo: "Vòng vàng quanh chuột", "Ring around the pointer";
    halo_hint: "Luôn đi theo chuột trong video", "It goes along with the pointer all the time";
    more_choices: "Thêm lựa chọn", "More choices";
    start_again: "Quay lại từ đầu", "Start again";
    start_again_now: "Quay lại từ đầu?", "Start again?";
    start_again_detail: "Phần đã quay sẽ vào thùng rác", "What was recorded so far goes to the bin";
    throw_away_recording: "Bỏ bản quay", "Throw away";
    keep_recording: "Quay tiếp", "Keep recording";
    start_now: "Bắt đầu ngay", "Start now";
    which_keys: "Hiện phím nào", "Which";
    only_shortcuts: "Chỉ phím tắt", "Only shortcuts";
    everything_typed: "Mọi phím gõ", "Everything typed";
    keys_size: "Cỡ phím", "Size of the keys";
    small: "Nhỏ", "Small";
    medium: "Vừa", "Medium";
    large: "Lớn", "Large";
    keys_stay: "Giữ trên màn hình", "Stay for";
    closing_the_window: "Khi đóng cửa sổ", "Closing the window";
    hides_to_tray: "Ẩn xuống khay", "Hides to the tray";
    quits: "Thoát hẳn", "Quits";
    after_a_recording: "Sau khi quay", "After a recording";
    after_card: "Thẻ nhỏ", "Card";
    after_open: "Mở video", "Open it";
    used_by_files: "Dung lượng đã dùng", "Used by recordings";
    rename: "Đổi tên", "Rename";
    new_name: "Tên mới", "New name";
    show_in_folder: "Hiện trong thư mục", "Show in folder";
    nothing_here_yet: "Chưa có gì", "Nothing here yet";
    nothing_here_hint: "Ảnh và video sẽ hiện ở đây", "Pictures and videos show up here";
    how_hidden: "Che bằng", "How";
    blurred: "Làm mờ", "Blur";
    same_as_last_time: "Như lần trước", "Same as last time";
    whole_screen: "Cả màn hình", "The whole screen";
    say_something: "Nói thử: thanh này phải chạy", "Say something: the bar should move";
    not_now: "Để sau", "Not now";
    still_recording_now: "Đang quay", "Still recording";
    still_recording_detail: "Dừng và giữ video trước khi thoát?", "Stop and keep the video before Arrodes closes?";
    go_on: "Quay tiếp", "Go on";
    stop_keep_quit: "Dừng, giữ và thoát", "Stop, keep and quit";
    export_runs: "Đang xuất video", "The export is still running";
    export_runs_detail: "Thoát bây giờ là dừng xuất. Bản quay vẫn còn", "Closing now stops it. The recording is safe";
    let_it_finish: "Để xuất xong", "Let it finish";
    stop_it: "Dừng xuất", "Stop it";
    tracks_of_exported: "Phần gốc của video đã xuất", "Tracks of exported videos";
    tracks_hint: "Video vẫn còn, nhưng không sửa lại được nữa", "The videos stay, but can no longer be edited";
    old_videos: "Video cũ hơn 90 ngày", "Videos older than 90 days";
    delete: "Xoá", "Delete";
    tracks_go: "Xuất xong thì xoá phần gốc", "Delete tracks after export";
    counting_space: "Đang tính…", "Counting…";
    record_something: "Quay video", "Record";
    no_microphone_now: "Không có micro", "No microphone";
    no_voice_in_video: "Video sẽ không có giọng nói", "The video will not have your voice";
    choose_one: "Chọn micro", "Choose one";
    record_without_it: "Quay không có tiếng", "Record without it";
    do_not_ask_again: "Đừng hỏi lại", "Do not ask again";
    free_some_space: "Dọn bớt", "Free some space";
    record_anyway: "Cứ quay", "Record";
    app_not_open: "Ứng dụng không còn mở", "The app is not open any more";
    choose_another: "Chọn cái khác", "Choose another";
    no_tab_chosen: "Chưa chọn tab nào", "No tab was chosen";
    no_tab_detail: "Chưa quay gì cả", "Nothing is recorded yet";
    ask_again: "Chọn lại", "Ask again";
    could_not_start: "Không bắt đầu quay được", "The recording could not start";
    copy_details: "Chép chi tiết", "Copy the details";
    microphone_lost: "Mất micro", "Microphone lost";
    still_without_voice: "Vẫn đang quay, không có giọng nói", "Still recording, without your voice";
    microphone_back: "Micro đã có lại", "Microphone is back";
    voice_again: "Đang thu giọng nói trở lại", "Recording your voice again";
    live: "Đang quay", "Live";
    still_picture: "Hình đứng yên", "Still picture";
    hidden_goes_on: "Ẩn đi thì vẫn quay tiếp", "Hidden, it goes on being recorded";
    go_to_the_tab: "Mở tab đó", "Go to the tab";
    see_previews: "Xem dạng ảnh nhỏ", "See them as previews";
    after_three_seconds: "Chụp sau 3 giây", "After 3 seconds";
    open_privacy: "Mở cài đặt quyền", "Open the settings";
    they_go_to_the_bin: "Các mục này vào thùng rác", "They go to the bin";
    keys_show_here: "Phím bấm hiện ở đây", "Pressed keys show here";
    mark_this_moment: "Đánh dấu lúc này", "Mark this moment";
    make_it_small: "Thu nhỏ", "Make it small";
    show_everything: "Hiện tất cả", "Show everything";
    throw_it_away: "Bỏ video này?", "Throw this recording away?";
    choose_tab_in_browser: "Chọn tab trong trình duyệt", "Choose the tab in the browser";
    too_slow_hint: "Thiếu một số hình. Tắt bớt app khác", "Some frames are missing. Close other apps";
    disk_is_scarce_hint: "Sẽ tự dừng kịp lúc và giữ lại video", "Stops by itself in time and keeps the video";
    keys_not_heard_hint: "App đang chạy bằng quyền quản trị. Hình vẫn quay bình thường", "This app runs as administrator. The picture is recorded as usual";
    app_is_hidden_hint: "Mở lại app, hoặc bấm Ẩn app để quay tiếp", "Bring it back, or hide it with the button";
    camera_lost: "Mất camera", "Camera lost";
    still_recording: "Vẫn đang quay màn hình", "Still recording the screen";
    in_a_browser: "Trong trình duyệt", "In a browser";
    set_up_camera: "Cài đặt camera", "Set the camera up";
    quick_video: "Có video ngay", "Quick";
    edit_first: "Chỉnh sửa trước", "Edit first";
    quick_video_hint: "Dừng là có video xong, chỉ còn cắt hai đầu", "A finished video at Stop, only to be trimmed";
    edit_first_hint: "Giữ riêng màn hình, camera và tiếng để cắt, phóng to rồi mới xuất", "Screen, camera and sound stay apart, to be cut and zoomed before the export";
    what_you_get: "Bạn nhận được", "What you get";
    not_with_a_tab: "Không dùng được với tab: trình duyệt chỉ đưa ra một video xong", "Not with a tab: the browser gives one finished video";
    show_in_the_video: "Hiện trong video", "Show in the video";
    frame_rate: "Số hình", "Frame rate";
    per_second: "Mỗi giây", "Per second";
    as_they_are_typed: "Ngay lúc gõ", "As they are typed";
    a_ring_at_each: "Một vòng ở mỗi lần bấm", "A ring at each one";
    with_a_ring: "Có vòng vàng", "With a yellow ring";
    as_it_is: "Như bình thường", "As it is";
    before_it_starts: "Trước khi quay", "Before it starts";
    choose_the_screen_next: "Tiếp theo là chọn màn hình", "Choose the screen next";
    choose_the_app_next: "Tiếp theo là chọn ứng dụng", "Choose the app next";
    choose_the_tab_next: "Tiếp theo là chọn tab", "Choose the tab next";
    drag_a_box_next: "Tiếp theo là kéo một khung", "Drag a box next";
    other_keys: "Đổi phím", "Other keys";
    draw_right_there: "Vẽ lên ảnh ngay chỗ vừa chụp", "Draw on it right where you took it";
    edit_a_picture: "Sửa ảnh", "Edit a picture";
    edit_a_video: "Sửa video", "Edit a video";
    capture: "Chụp và quay", "Capture";
    keep_it: "Lưu giữ", "Keep";
    lately: "Gần đây", "Lately";
    drop_a_picture: "Thả ảnh vào đây", "Drop a picture here";
    or_paste_one: "Hoặc bấm Ctrl V để dán", "Or press Ctrl V to paste one";
    open_a_picture: "Mở ảnh", "Open a picture";
    new_sheet: "Trang mới", "New sheet";
    drop_a_video: "Thả video vào đây", "Drop a video here";
    yours_or_any_other: "Bản quay của bạn, hoặc bất kỳ video nào", "A recording of yours, or any other video";
    open_the_video: "Mở video", "Open a video";
    record_one: "Quay một video", "Record one";
    every_click_a_step: "Mỗi lần bấm là một bước", "Every click becomes a step";
    a_picture_and_a_line: "Mỗi bước một ảnh và một dòng, để dán vào báo cáo", "A picture and a line for each, to paste into a report";
    start_with_the_first: "Bắt đầu với bước đầu tiên", "Start with the first step";
    start_with_hint: "Đổi được ngay cạnh nút quay", "Can be changed beside the record button";
    automatic: "Tự động", "Automatic";
    resolution: "Độ phân giải", "Resolution";
    pictures_a_second: "Số hình mỗi giây", "Pictures a second";
    camera_offers: "Chỉ có những gì camera này hỗ trợ. Tự động là 720p, 30 hình mỗi giây", "Only what this camera offers. Automatic is 720p with 30 pictures a second";
    nothing_to_set: "Camera này không cho chỉnh gì", "This camera has nothing to set";
    flicker: "Chống nháy đèn", "Flicker of lamps";
    back_to_defaults: "Về mặc định", "Back to the defaults";
    corners: "Bo góc", "Corners";
    mirrored_hint: "Bạn thấy mình như trong gương", "You see yourself as in a mirror";
    upside_down: "Lộn ngược", "Turned upside down";
    border: "Viền", "Border";
    where_it_stands: "Vị trí", "Where it stands";
    remember_place: "Nhớ chỗ tôi kéo tới", "Remember where I drag it";
    drag_it_while_recording: "Khi đang quay, kéo đi đâu cũng được", "While recording it can be dragged anywhere";
    look: "Kiểu dáng", "Look";
    place: "Vị trí", "Place";
    kept_for_camera: "Lưu riêng cho camera này. Đổi gì thấy ngay", "Kept for this camera. Every change is seen at once";
    speed: "Tốc độ", "Speed";
    remove_this_part: "Bỏ đoạn này", "Remove this part";
    no_camera_recorded: "Bản quay này không có camera", "No camera was recorded";
    elsewhere_from_here: "Từ đây đổi chỗ khác", "Another place from here on";
    how_close: "Phóng to mức nào", "How close";
    press_to_look_there: "Bấm vào ảnh để phóng to đúng chỗ đó", "Press the picture to look right there";
    remove_this_zoom: "Bỏ lần phóng to này", "Remove this zoom";
    zoom_at_clicks: "Phóng to ở mọi cú bấm", "Zoom at every click";
    zoom: "Phóng to", "Zoom";
    nobody_clicked: "Video này không có cú bấm nào", "Nobody clicked in this video";
    press_zoom: "Bấm Phóng to để lại gần tại vạch đỏ", "Press Zoom to come closer at the red line";
    sound: "Âm thanh", "Sound";
    hide: "Che", "Hide";
    hidden: "Chỗ che", "Hidden";
    keys_and_clicks: "Phím, chuột", "Keys, clicks";
    click: "Bấm chuột", "Click";
    crop_the_video: "Cắt khung hình", "Crop the video";
    crop_it: "Cắt khung", "Crop";
    how_to_crop_the_video: "Kéo chuột quanh phần muốn giữ. Muốn video ngắn lại thì kéo hai đầu của nó trên dòng thời gian", "Drag around the part to keep. To make the video shorter, pull its ends on the timeline";
    whole_picture: "Cả khung hình", "Whole picture";
    unreadable_hint: "File trong thư mục này bị thiếu hoặc hỏng", "A file in its folder is missing or broken";
    export: "Xuất video", "Export";
    as_recorded: "Như bản quay", "As recorded";
    smaller_file: "File nhỏ hơn", "Smaller file";
    good: "Tốt", "Good";
    export_the_video: "Xuất video", "Export the video";
    watch: "Xem", "Watch";
    clicks_hint: "Vòng tròn ở chỗ bấm chuột", "A ring where the mouse is pressed";
    keys_off_for_passwords: "Tắt khi gõ mật khẩu", "Turn them off while typing a password";
    camera_details: "Chi tiết camera", "More about the camera";
    camera_details_hint: "Độ phân giải, hình, kiểu dáng, vị trí", "Resolution, picture, look and place";
    start_with: "Mặc định", "Start with";
    smoother_and_larger: "Nhiều hơn thì mượt hơn, file lớn hơn", "More is smoother, and a larger file";
    after_a_picture: "Sau khi chụp", "After a picture";
    after_tools: "Vẽ lên ảnh", "Draw on it";
    after_copy: "Chỉ chép", "Only copy";
    camera_and_keys: "Camera và phím", "Camera and keys";
    not_set: "Chưa đặt", "Not set";
    not_saved: "Chưa lưu", "Not saved";
    last_is_in_the_library: "Ảnh trước nằm trong Thư viện", "The last picture is in the Library";
    not_exported: "Chưa xuất", "Not exported";
    edit_it: "Chỉnh sửa", "Edit";
    everywhere: "Ở mọi nơi", "Everywhere";
    while_recording: "Khi đang quay", "While recording";
    on_a_picture: "Khi vẽ lên ảnh", "On a picture";
    while_dragging: "Khi đang kéo", "While dragging";
    in_the_editor: "Khi chỉnh sửa video", "In the video editor";
    marks_with_mouse: "Vẽ bằng chuột", "Marks, with the mouse";
    over_a_mark: "Trên một nét", "Over a mark";
    four_arrows: "Bốn mũi tên", "Four arrows";
    over_a_mark_does: "Bấm để chọn, kéo để di chuyển", "Press to choose it, drag to move it";
    over_a_corner: "Trên góc hoặc cạnh", "Over a corner or a side";
    two_arrows: "Hai mũi tên", "Two arrows";
    over_a_corner_does: "Kéo để đổi cỡ, phía đối diện đứng yên", "Drag to resize; the opposite side stays";
    over_an_end: "Trên đầu mũi tên", "Over an end of an arrow";
    cross: "Dấu cộng", "Cross";
    over_an_end_does: "Kéo đi đâu cũng được, đầu kia đứng yên", "Drag it anywhere; the other end stays";
    over_the_turn: "Trên núm phía trên", "Over the handle above it";
    a_hand: "Bàn tay", "Hand";
    over_the_turn_does: "Kéo để xoay", "Drag to turn it";
    in_words: "Trong chữ đang gõ", "In words being typed";
    text_cursor: "Con trỏ chữ", "Text cursor";
    in_words_does: "Bấm đúp để mở lại", "Double click to open them again";
    keep_the_shape: "Giữ tỉ lệ, hoặc đường thẳng", "Keep the shape, or a straight line";
    around_the_middle: "Từ giữa ra", "From the middle";
    move_by_one: "Dịch một điểm", "Move by one";
    move_by_ten: "Dịch mười điểm", "Move by ten";
    press_f1: "Bấm F1 ở bất kỳ cửa sổ nào để mở lại", "Press F1 in any window to come back here";
    change_shortcuts: "Đổi phím tắt", "Change the shortcuts";
    welcome: "Chào mừng đến với Arrodes", "Welcome to Arrodes";
    check_once: "Xem qua một lần, rồi quay", "Check this once, then record";
    two_keys: "Hai phím cần nhớ", "Two keys to remember";
    three_keys: "Ba phím cần nhớ", "Three keys to remember";
    everything_around: "Mọi thứ, quanh con trỏ", "Everything, around the pointer";
    call_the_ring: "Gọi vòng tròn", "Call the ring";
    line_on_the_edge: "Vạch ở mép màn hình", "Line on the edge";
    choose_what_is_in_it: "Chọn thứ có trong đó", "Choose what is in it";
    hide_it_for_an_hour: "Ẩn một giờ", "Hide it for an hour";
    turn_it_off: "Tắt đi", "Turn it off";
    put_it_back: "Hiện lại", "Put it back";
    line_away_for_an_hour: "Vạch ẩn trong một giờ", "The line is away for an hour";
    line_comes_back: "Hết giờ nó tự hiện lại. Phím vẫn gọi được vòng tròn", "It comes back by itself. The keys still call the ring";
    line_is_off: "Vạch đã tắt", "The line is off";
    line_on_again: "Bật lại trong Cài đặt, hoặc ở menu của biểu tượng dưới khay", "Turn it on again in Settings, or in the menu of the tray";
    still_calls_it: "vẫn gọi được vòng tròn", "still calls the ring";
    calls_it_anywhere: "gọi nó từ mọi app", "calls it from any app";
    hold_flick_and_let_go: "Giữ, hất, thả", "Hold, flick, let go";
    flick_with_usual_keys: "Giữ Alt và phím dưới Esc, hất chuột lên, rồi thả", "Hold Alt and the key below Esc, flick the mouse up, let go";
    or_with_no_mouse: "Hoặc không cần chuột", "Or with no mouse";
    press_the_number: "Gọi vòng tròn, rồi bấm số của thứ bạn cần", "Call the ring, then press the number of what you want";
    then: "rồi", "then";
    forgot_the_keys: "Quên phím?", "Forgot the keys?";
    skip: "Bỏ qua", "Skip";
    you_know_the_ring: "Bạn đã biết dùng vòng tròn", "You know the ring";
    see_this_again: "Muốn xem lại thì vào Cài đặt, Vòng tròn", "It is in Settings, Ring, if you want to see this again";
    once_more: "Làm lại", "Once more";
    run_one: "Chạy một thứ", "Run one";
    flick_and_let_go: "Hất rồi thả", "Flick and let go";
    or_its_number: "Hoặc số của nó, 1 đến 8", "Or its number, 1 to 8";
    put_it_away: "Cất đi", "Put it away";
    all_good: "Ổn rồi", "All good";
    not_heard: "Không nghe thấy", "Not heard";
    ready: "Sẵn sàng", "Ready";
    change_it: "Đổi", "Change";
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
    pub fn picture_number(self, n: usize) -> String {
        say!(self, "Ảnh {n}", "Picture {n}")
    }

    #[must_use]
    pub fn next_at_a_rate(self, next: &str, rate: u32) -> String {
        say!(self, "{next}, {rate} hình một giây", "{next}, {rate} a second")
    }

    pub fn flick_with_keys(self, keys: &str) -> String {
        say!(self, "Giữ {keys}, hất chuột lên, rồi thả", "Hold {keys}, flick the mouse up, let go")
    }

    pub fn find_the_line(self, side: EdgeSide, presses: bool) -> String {
        let (vi, en) = match side {
            EdgeSide::Left => ("trái", "left"),
            EdgeSide::Right => ("phải", "right"),
            EdgeSide::Top => ("trên", "top"),
            EdgeSide::Bottom => ("dưới", "bottom"),
        };
        if presses {
            say!(self, "Bấm vào vạch mảnh ở mép {vi}", "Press the thin line at the {en} edge")
        } else {
            say!(self, "Để con trỏ trên vạch mảnh ở mép {vi}", "Rest the pointer on the thin line at the {en} edge")
        }
    }

    pub fn step_of(self, step: usize, count: usize) -> String {
        say!(
            self,
            "{step} trên {count}. Lúc tập không có gì bị chụp",
            "{step} of {count}. Nothing is taken while you practise"
        )
    }

    pub fn nothing_named(self, text: &str) -> String {
        say!(self, "Không có gì mang tên “{text}”", "Nothing with “{text}” in the name")
    }

    pub fn none_of_kind_named(self, kind: Kind, text: &str) -> String {
        let (vi, en) = match kind {
            Kind::Steps => ("bước nào", "steps"),
            Kind::Picture => ("ảnh nào", "pictures"),
            Kind::Video | Kind::Project => ("video nào", "videos"),
        };
        say!(self, "Không có {vi} mang tên “{text}”", "No {en} with “{text}” in the name")
    }

    pub fn others_with_it(self, count: usize) -> String {
        if count == 1 {
            say!(self, "Có 1 thứ khác mang tên đó", "There is 1 other with it")
        } else {
            say!(self, "Có {count} thứ khác mang tên đó", "There are {count} others with it")
        }
    }

    pub fn of_most(self, count: usize, most: usize) -> String {
        say!(self, "{count} trên {most}", "{count} of {most}")
    }

    /// Keys that have a use already, and which.
    pub fn keys_are(self, keys: &str, what: &str) -> String {
        say!(self, "{keys} là {what}. Bấm phím khác", "{keys} is {what}. Press others")
    }

    pub fn ring_keys_are_taken(self, keys: &str) -> String {
        say!(self, "App khác đã lấy {keys}. Bấm phím khác", "Another program took {keys}. Press others")
    }

    #[must_use]
    pub const fn system_use(self, what: SystemUse) -> &'static str {
        let (vi, en) = match what {
            SystemUse::WindowMenu => ("của Windows, mở menu cửa sổ", "Windows, for the menu of a window"),
            SystemUse::NextApp => ("của Windows, đổi qua app khác", "Windows, to go from app to app"),
            SystemUse::CloseApp => ("của Windows, đóng app", "Windows, to close an app"),
        };
        match self.0 {
            Language::Vietnamese => vi,
            Language::English => en,
        }
    }

    pub fn ring_hint(self, count: usize) -> String {
        say!(self, "Hất chuột, hoặc bấm 1 đến {count}", "Flick, or press 1 to {count}")
    }

    pub fn with_sound(self, what: &str, sound: bool) -> String {
        if sound {
            say!(self, "{what}, có tiếng", "{what}, with sound")
        } else {
            what.to_owned()
        }
    }

    pub fn saves_seconds(self, seconds: u64) -> String {
        say!(self, "Lưu {seconds} giây", "Saves {seconds} seconds")
    }

    pub fn made_today(self, count: usize) -> String {
        say!(self, "{count} file hôm nay", "{count} from today")
    }

    pub fn region_of(self, width: u32, height: u32) -> String {
        say!(self, "Vùng {width} × {height}", "Region, {width} × {height}")
    }

    pub fn and_it_is_saved(self, time: &str) -> String {
        say!(self, "{time}, và được lưu", "{time}, and it is saved")
    }

    pub fn so_far(self, count: u32) -> String {
        say!(self, "Đã có {count}", "{count} so far")
    }

    pub fn screen_number(self, n: usize) -> String {
        say!(self, "Màn hình {n}", "Screen {n}")
    }

    #[must_use]
    pub fn part_number(self, n: usize) -> String {
        say!(self, "Đoạn {n}", "Part {n}")
    }

    #[must_use]
    pub fn mark_number(self, n: usize) -> String {
        say!(self, "Dấu {n}", "Mark {n}")
    }

    #[must_use]
    pub fn marked(self, n: u32) -> String {
        say!(self, "Đã đánh dấu, {n} chỗ", "Marked, {n} so far")
    }

    #[must_use]
    pub fn show_it(self, name: &str) -> String {
        say!(self, "Hiện {name}", "Show {name}")
    }

    #[must_use]
    pub fn hold_it_fast(self, name: &str) -> String {
        say!(self, "Giữ cố định {name}", "Hold fast {name}")
    }

    #[must_use]
    pub fn change_places_hint(self, way: &str) -> String {
        say!(self, "{way}. Thả một ảnh lên ảnh khác để đổi chỗ", "{way}. Drop one on another to change places")
    }

    #[must_use]
    pub fn only_this_part(self, width: u32, height: u32) -> String {
        say!(
            self,
            "{width} × {height}. Làm việc ở chỗ khác, video vẫn chỉ quay phần này",
            "{width} × {height}. Work anywhere else, the video stays on this"
        )
    }

    #[must_use]
    pub fn camera_runs(self, width: u32, height: u32, arriving: u32) -> String {
        say!(
            self,
            "{width} × {height}, đang nhận {arriving} hình mỗi giây",
            "{width} × {height}, {arriving} pictures a second, as they arrive now"
        )
    }

    #[must_use]
    pub fn show_the_steps(self, count: usize) -> String {
        say!(self, "Xem {count} bước đã ghi", "Show the {count} steps")
    }

    pub fn save_the_changes(self, name: &str) -> String {
        say!(self, "Lưu thay đổi của {name}?", "Save the changes to {name}?")
    }

    pub fn write_over(self, name: &str) -> String {
        say!(self, "Ghi đè lên {name}?", "Write over {name}?")
    }

    pub fn typeface_is_missing(self, name: &str, usual: &str) -> String {
        say!(
            self,
            "Máy này không có {name}. Đang hiện bằng {usual}",
            "{name} is not on this computer. {usual} is shown in its place"
        )
    }

    pub fn keep_under(self, limit: u64) -> String {
        say!(self, "Giữ dưới {limit} MB", "Keep it under {limit} MB")
    }

    pub fn too_long_for(self, limit: u64, minutes: u64) -> String {
        say!(
            self,
            "Quá dài cho {limit} MB. Khoảng {minutes} phút thì vừa: hãy cắt bớt",
            "Too long for {limit} MB. About {minutes} minutes would fit: trim it"
        )
    }

    pub fn recorded_at(self, what: &str) -> String {
        say!(self, "đã quay ở {what}", "recorded at {what}")
    }

    pub fn gif_of(self, length: &str) -> String {
        say!(self, "GIF, {length}", "GIF, {length}")
    }

    pub fn making_the_gif(self, part: f32) -> String {
        say!(self, "Đang tạo GIF, {part:.0} %", "Making the GIF, {part:.0} %")
    }

    pub fn gif_facts(self, fps: u32) -> String {
        say!(self, "{fps} hình/giây, không có tiếng", "{fps} frames a second, no sound")
    }

    pub fn picture_facts(self, width: u32, height: u32, fps: u32) -> String {
        say!(self, "{width} × {height}, {fps} hình/giây", "{width} × {height}, {fps} frames a second")
    }

    /// How far the making of a file is, with the time that is left once it can be told.
    pub fn made_so_far(self, part: f32, left: Option<u64>) -> String {
        let part = format!("{:.0}", part * 100.0);
        match left {
            Some(left) => say!(
                self,
                "{part} %, còn khoảng {left} giây. Có thể đóng cửa sổ này",
                "{part} %, about {left} s left. You can close the window"
            ),
            None => say!(self, "{part} %. Có thể đóng cửa sổ này", "{part} %. You can close the window"),
        }
    }

    /// The size of a file as it is.
    pub fn megabytes(self, bytes: u64) -> String {
        let tenths = bytes.div_ceil(100_000);
        let (whole, tenth) = (tenths / 10, tenths % 10);
        say!(self, "{whole},{tenth} MB", "{whole}.{tenth} MB")
    }

    pub fn file_in(self, size: &str, folder: &str) -> String {
        say!(self, "{size}, trong thư mục {folder}", "{size}, in the folder {folder}")
    }

    pub fn between(self, from: &str, to: &str) -> String {
        say!(self, "{from} đến {to}", "{from} to {to}")
    }

    pub fn export_title(self, name: &str) -> String {
        say!(self, "Xuất: {name}", "Export: {name}")
    }

    pub fn marks_here(self, count: usize) -> String {
        say!(self, "{count} dấu ở đây", "{count} marks here")
    }

    pub fn copy_saved(self, name: &str) -> String {
        say!(self, "Đã lưu bản sao: {name}", "Saved as {name}")
    }

    pub fn of_length(self, length: &str) -> String {
        say!(self, "trên {length}", "of {length}")
    }

    #[must_use]
    pub fn edit_title(self, name: &str) -> String {
        say!(self, "Chỉnh sửa: {name}", "Edit: {name}")
    }

    /// What will be gone, when a recording is thrown away.
    #[must_use]
    pub fn seconds_are_gone(self, seconds: u64) -> String {
        say!(self, "{seconds} giây đã quay sẽ vào thùng rác", "The {seconds} seconds so far go to the bin")
    }

    #[must_use]
    pub fn little_room(self, free: &str) -> String {
        say!(self, "Chỉ còn {free}", "Only {free} left")
    }

    #[must_use]
    pub fn room_for(self, minutes: u64) -> String {
        say!(
            self,
            "Quay được khoảng {minutes} phút. Hết chỗ thì tự dừng và vẫn giữ video",
            "That is about {minutes} minutes. The recording stops by itself and is kept"
        )
    }

    #[must_use]
    pub fn was_closed(self, name: &str) -> String {
        say!(self, "{name} đã đóng", "{name} was closed")
    }

    #[must_use]
    pub fn delete_files(self, count: usize) -> String {
        say!(self, "Xoá {count} mục?", "Delete {count} files?")
    }

    /// A heap of files.
    #[must_use]
    pub fn files_and_size(self, count: usize, size: &str) -> String {
        say!(self, "{count} mục, {size}", "{size} in {count}")
    }

    /// The room on the disk, both already as a person reads them.
    #[must_use]
    pub fn used_by_recordings(self, size: &str) -> String {
        say!(self, "Đã dùng {size}", "{size} used by recordings")
    }

    #[must_use]
    pub fn still_free(self, size: &str) -> String {
        say!(self, "Còn trống {size}", "{size} free")
    }

    #[must_use]
    pub fn used_and_free(self, used: &str, free: &str) -> String {
        say!(self, "{used}, còn trống {free}", "{used}, {free} free")
    }

    /// The colours for drawing, in the order in which they are offered.
    #[must_use]
    pub const fn colours(self) -> [&'static str; 9] {
        match self.0 {
            Language::Vietnamese => ["Đỏ", "Vàng", "Xanh lá", "Xanh dương", "Trắng", "Đen", "Cam", "Tím", "Xanh ngọc"],
            Language::English => ["Red", "Amber", "Green", "Blue", "White", "Black", "Orange", "Violet", "Teal"],
        }
    }

    #[must_use]
    pub const fn control(self, control: Control) -> &'static str {
        let (vi, en) = match control {
            Control::Brightness => ("Độ sáng", "Brightness"),
            Control::Contrast => ("Tương phản", "Contrast"),
            Control::Hue => ("Sắc màu", "Hue"),
            Control::Backlight => ("Bù ngược sáng", "Backlight"),
            Control::WhiteBalance => ("Cân bằng trắng", "White balance"),
            Control::Exposure => ("Phơi sáng", "Exposure"),
            Control::Focus => ("Lấy nét", "Focus"),
            Control::Zoom => ("Phóng to", "Zoom"),
            Control::Saturation => ("Độ đậm màu", "Saturation"),
            Control::Sharpness => ("Độ nét", "Sharpness"),
        };
        match self.0 {
            Language::Vietnamese => vi,
            Language::English => en,
        }
    }

    #[must_use]
    pub fn seconds(self, n: u64) -> String {
        say!(self, "{n} giây", "{n} s")
    }

    /// A browser with several windows has them numbered.
    #[must_use]
    pub fn browser_window(self, name: &str, number: usize) -> String {
        if number < 2 {
            return name.to_owned();
        }
        say!(self, "{name}, cửa sổ {number}", "{name}, window {number}")
    }

    #[must_use]
    pub fn tab_named(self, title: &str) -> String {
        say!(self, "Tab: {title}", "Tab: {title}")
    }

    #[must_use]
    pub fn recorded_behind_others(self, browser: &str) -> String {
        say!(self, "Trong {browser}. Sang tab hay app khác vẫn quay", "In {browser}, also while you are elsewhere")
    }

    #[must_use]
    pub fn open_files(self, count: usize) -> String {
        say!(self, "{count} file đang mở", "{count} open files")
    }

    #[must_use]
    pub fn save_so_many(self, count: usize) -> String {
        if count == 1 {
            return say!(self, "Lưu ảnh này trước khi đóng?", "Save this picture before closing?");
        }
        say!(self, "Lưu {count} ảnh trước khi đóng?", "Save {count} pictures before closing?")
    }

    #[must_use]
    pub fn goes_on_exporting(self, name: &str) -> String {
        say!(
            self,
            "Video “{name}” vẫn đang xuất. Nó chạy tiếp, xong sẽ có thông báo",
            "The video “{name}” is still being exported. It goes on, and a message comes when it is done"
        )
    }

    #[must_use]
    pub fn saved_as(self, name: &str) -> String {
        say!(self, "Đã lưu {name}", "Saved as {name}")
    }

    #[must_use]
    pub fn sign_named(self, sign: &str) -> String {
        say!(self, "Dấu {sign}", "Number {sign}")
    }

    #[must_use]
    pub fn shows_now(self, title: &str) -> String {
        say!(self, "Đang hiện: {title}", "In front: {title}")
    }

    #[must_use]
    pub fn you_will_see_yourself(self, camera: &str) -> String {
        say!(self, "{camera}. Bạn sẽ thấy mình trên màn hình", "{camera}. You will see yourself on the screen")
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
    pub fn press_again_to_cancel(self, keys: &str) -> String {
        say!(self, "Esc hoặc {keys} để hủy", "Esc or {keys} cancels")
    }

    #[must_use]
    pub fn how_to_quit(self, keys: &str) -> String {
        say!(
            self,
            "{keys} để mở lại; bấm chuột phải vào icon cạnh đồng hồ để thoát",
            "{keys} opens it again; right-click its icon by the clock to quit"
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
        say!(self, "Lưu {n} giây vừa rồi", "Save the last {n} seconds")
    }

    /// The nine places of a picture, from the upper left to the lower right.
    #[must_use]
    pub const fn nine_places(self) -> [&'static str; 9] {
        match self.0 {
            Language::Vietnamese => {
                ["Trên trái", "Trên giữa", "Trên phải", "Trái", "Giữa", "Phải", "Dưới trái", "Dưới giữa", "Dưới phải"]
            }
            Language::English => [
                "Upper left",
                "Upper middle",
                "Upper right",
                "Left",
                "Middle",
                "Right",
                "Lower left",
                "Lower middle",
                "Lower right",
            ],
        }
    }

    /// The size of a file, to a tenth of a megabyte.
    #[must_use]
    /// While it is only reckoned: a tenth would promise more than is known.
    pub fn about_whole_size(self, bytes: u64) -> String {
        let whole = (bytes + 500_000) / 1_000_000;
        say!(self, "Khoảng {whole} MB", "About {whole} MB")
    }

    pub fn about_size(self, bytes: u64) -> String {
        let tenths = bytes.div_ceil(100_000);
        let (whole, tenth) = (tenths / 10, tenths % 10);
        say!(self, "Khoảng {whole},{tenth} MB", "About {whole}.{tenth} MB")
    }

    #[must_use]
    pub fn step_count(self, n: &str) -> String {
        say!(self, "{n} bước", "{n} steps")
    }

    #[must_use]
    pub fn chosen(self, n: usize) -> String {
        say!(self, "Đã chọn {n}", "{n} chosen")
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
    /// A deed as the settings explain it.
    #[must_use]
    pub const fn deed_long(self, deed: Deed) -> &'static str {
        let (vi, en) = match deed {
            Deed::Ring => ("Gọi vòng tròn", "Call the ring"),
            Deed::Picture => return self.take_a_picture(),
            Deed::Video => return self.record_or_stop(),
            Deed::LastRegion => ("Chụp lại vùng lần trước", "Capture the last region again"),
            Deed::HideKeys => ("Ẩn phím khi gõ mật khẩu", "Hide keys while typing a password"),
            Deed::Pause => ("Tạm dừng, hoặc quay tiếp", "Pause, or go on"),
            Deed::Open => ("Mở cửa sổ chính", "Open the main window"),
            Deed::Replay | Deed::Draw | Deed::Mark | Deed::Steps => return self.deed(deed),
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
            Deed::Pause => self.pause(),
            Deed::Draw => self.draw_on_the_screen(),
            Deed::Mark => self.mark_this_moment(),
            Deed::Steps => self.record_steps(),
            Deed::Ring | Deed::Open => self.deed_long(deed),
        }
    }

    #[must_use]
    pub fn tray(self, settings: &Settings, paused: bool, (rings, edges): (bool, bool)) -> TrayMenus {
        let entry = |text: &str, call: Call| TrayLine::Entry { text: text.to_owned(), keys: String::new(), call };
        let deed = |text: &str, deed: Deed| TrayLine::Entry {
            text: text.to_owned(),
            keys: hotkey_text(settings.hotkeys.get(deed)),
            call: Call::Deed(deed),
        };
        let mut waiting = vec![
            deed(self.record(), Deed::Video),
            deed(self.take_picture(), Deed::Picture),
            deed(&self.save_moments(settings.replay_seconds), Deed::Replay),
            deed(self.record_steps(), Deed::Steps),
            TrayLine::Between,
            deed(self.call_the_ring(), Deed::Ring),
            TrayLine::Flag {
                text: self.line_on_the_edge().to_owned(),
                on: settings.ring.edge.on,
                call: Call::EdgeLine,
            },
            TrayLine::Between,
            entry(self.edit_a_picture(), Call::EditPicture),
            entry(self.edit_a_video(), Call::EditVideo),
            entry(self.library(), Call::Library),
            entry(self.show_folder(), Call::Folder),
            entry(self.settings(), Call::Settings),
            TrayLine::Entry { text: self.hotkeys().to_owned(), keys: String::new(), call: Call::Shortcuts },
            entry(self.show_logs(), Call::Logs),
            TrayLine::Between,
            entry(self.quit(), Call::Quit),
        ];
        // what cannot be done here, or has nothing that calls it, is no line of the menu
        waiting.retain(|line| match line {
            TrayLine::Entry { call: Call::Deed(Deed::Ring), .. } => rings,
            TrayLine::Flag { call: Call::EdgeLine, .. } => edges,
            _ => true,
        });
        waiting.dedup_by(|next, line| *next == TrayLine::Between && *line == TrayLine::Between);
        let recording = vec![
            TrayLine::Title(self.recording_for("0:00")),
            deed(self.stop(), Deed::Video),
            deed(if paused { self.go_on() } else { self.pause() }, Deed::Pause),
            deed(self.mark_this_moment(), Deed::Mark),
            entry(self.start_again(), Call::StartAgain),
            entry(self.throw_away_recording(), Call::ThrowAway),
        ];
        TrayMenus { waiting, recording }
    }

    /// The first line of the menu of the tray while something is recorded.
    #[must_use]
    pub fn recording_for(self, time: &str) -> String {
        say!(self, "Đang quay, {time}", "Recording, {time}")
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
            for text in [words.how_to_quit("K"), words.keys_are_taken("K")] {
                assert!(text.contains('K'), "{text}");
            }
            assert!(Deed::ALL.iter().all(|deed| !words.deed_long(*deed).is_empty()));
        }
    }
}
