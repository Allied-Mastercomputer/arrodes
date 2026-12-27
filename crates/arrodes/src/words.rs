//! Every text of the interface, in Vietnamese and English side by side, so none is forgotten in one of them.

use arrodes_core::camera::Control;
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
    picture_quality: "Chất lượng", "Quality";
    redo: "Làm lại", "Redo";
    record_or_stop: "Quay, hoặc dừng", "Record, or stop";
    pause_or_go_on: "Tạm dừng, hoặc quay tiếp", "Pause, or go on";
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
    join_and_arrange: "Ghép và sắp xếp", "Join and arrange";
    join_with_others: "Ghép với ảnh khác", "Join with other pictures";
    open_in_a_window: "Mở trong cửa sổ", "Open in a window";
    close_keep_nothing: "Đóng, không giữ gì", "Close, keep nothing";
    put_pictures_here: "Đặt ảnh vào đây", "Put pictures here";
    put_pictures_hint: "Dán Ctrl V, kéo thả file, hoặc chụp ngay", "Ctrl V, drop files, or take one now";
    join_pictures: "Ghép ảnh", "Join pictures";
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
    camera_unplugged: "Camera đã bị rút. Vẫn quay tiếp, không có khuôn mặt", "Camera unplugged. Recording goes on without it";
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
    choose_what: "Chọn thứ cần quay", "Choose what to record";
    tab_hint: "Trình duyệt sẽ hỏi bạn chọn tab nào. Video bắt đầu ngay khi bạn chọn xong", "The browser asks which tab. The video begins with your answer";
    use_the_apps_below: "Dùng app bên dưới", "Use the apps below";
    clear_all: "Xóa hết", "Clear all";
    lay_it_flat: "Đặt nằm ngang", "Lay it flat";
    stand_it_upright: "Dựng đứng", "Stand it upright";
    set_up_this_bar: "Tùy chỉnh thanh này", "Set up this bar";
    stop_drawing: "Thôi vẽ", "Stop drawing";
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
    more: "Thêm", "More";
    mark_this_moment: "Đánh dấu lúc này", "Mark this moment";
    smaller_bar: "Thu gọn thanh", "Smaller bar";
    throw_it_away: "Bỏ video này?", "Throw this recording away?";
    press_again: "Bấm lần nữa để bỏ", "Press it once more";
    choose_tab_in_browser: "Chọn tab trong trình duyệt", "Choose the tab in the browser";
    too_slow_hint: "Thiếu một số hình. Tắt bớt app khác", "Some frames are missing. Close other apps";
    disk_is_scarce_hint: "Sẽ tự dừng khi gần đầy và giữ lại video", "It stops by itself in time and keeps the video";
    app_is_hidden_hint: "Mở lại app, hoặc bấm Ẩn app để quay tiếp", "Bring it back, or hide it with the button";
    camera_lost: "Mất camera", "Camera lost";
    still_recording: "Vẫn đang quay màn hình", "Still recording the screen";
    a_browser_tab: "Chỉ một tab", "A single tab";
    set_up_camera: "Cài đặt camera", "Set the camera up";
    quick_video: "Có video ngay", "Quick";
    edit_first: "Chỉnh sửa trước", "Edit first";
    quick_video_hint: "Dừng là có file video", "A video as soon as you stop";
    edit_first_hint: "Cắt, phóng to, che trước khi xuất", "Cut, zoom and hide before the video is made";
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
    fast_is_silent: "Đoạn đổi tốc độ không có tiếng", "A part with another speed has no sound";
    cut_at_line: "Cắt tại vạch đỏ", "Cut at the red line";
    remove_this_part: "Bỏ đoạn này", "Remove this part";
    no_camera_recorded: "Bản quay này không có camera", "No camera was recorded";
    no_face_here: "Không có khuôn mặt ở đoạn này. Di vạch đỏ tới đoạn có", "There is no face here. Move the red line to a part with one";
    show_in_this_part: "Hiện ở đoạn này", "Show in this part";
    from_here_on: "Từ đây đổi chỗ khác", "Another place from here on";
    how_close: "Phóng to mức nào", "How close";
    follow_the_mouse: "Theo con chuột", "Follow the mouse";
    press_to_look_there: "Bấm vào ảnh để phóng to đúng chỗ đó", "Press the picture to look right there";
    remove_this_zoom: "Bỏ lần phóng to này", "Remove this zoom";
    zoom_hint: "Chọn một khối phóng to trên dòng thời gian, hoặc thêm mới", "Choose a zoom on the timeline, or add one";
    zoom_here: "Phóng to tại đây", "Zoom here";
    zoom_at_clicks: "Phóng to ở mọi cú bấm", "Zoom at every click";
    zoom: "Phóng to", "Zoom";
    sound: "Âm thanh", "Sound";
    hide: "Che", "Hide";
    hide_by_dragging: "Kéo một khung lên ảnh để che mật khẩu, tên hoặc số. Chỗ đó bị che trong suốt khối của nó trên dòng thời gian", "Drag over a password, a name or a number in the picture. That place stays hidden for as long as its block on the timeline";
    hidden: "Chỗ che", "Hidden";
    marks: "Đánh dấu", "Marks";
    keys_and_clicks: "Phím, chuột", "Keys, clicks";
    click: "Bấm chuột", "Click";
    cut_here: "Cắt tại đây", "Cut here";
    crop_the_video: "Cắt khung hình", "Crop the video";
    whole_picture: "Cả khung hình", "Whole picture";
    unreadable_hint: "File trong thư mục này bị thiếu hoặc hỏng", "A file in its folder is missing or broken";
    export: "Xuất video", "Export";
    saved_as_you_go: "Tự lưu khi bạn sửa. Bản quay gốc không bao giờ bị đổi", "Saved as you go. The recording itself is never changed";
    gif_no_sound: "GIF, không tiếng", "GIF, no sound";
    as_recorded: "Như bản quay", "As recorded";
    smaller_file: "File nhỏ hơn", "Smaller file";
    good: "Tốt", "Good";
    best: "Đẹp nhất", "Best";
    format: "Định dạng", "Format";
    export_the_video: "Xuất video", "Export the video";
    you_can_close_editor: "Có thể đóng cửa sổ này", "You can close the editor";
    exported: "Đã xuất xong", "Exported";
    watch: "Xem", "Watch";
    export_stopped: "Xuất video bị dừng", "The export stopped";
    pointer_on_pictures: "Áp dụng cho ảnh chụp", "For pictures";
    clicks_hint: "Vòng tròn ở chỗ bấm chuột", "A ring where the mouse is pressed";
    keys_off_for_passwords: "Tắt khi gõ mật khẩu", "Turn them off while typing a password";
    camera_details: "Chi tiết camera", "More about the camera";
    camera_details_hint: "Độ phân giải, hình, kiểu dáng, vị trí", "Resolution, picture, look and place";
    colours_of_the_app: "Màu của app", "Colours";
    start_with: "Mặc định", "Start with";
    smoother_and_larger: "Nhiều hơn thì mượt hơn, file lớn hơn", "More is smoother, and a larger file";
    after_a_picture: "Sau khi chụp", "After a picture";
    after_tools: "Hiện công cụ vẽ", "Show the tools";
    after_copy: "Chỉ chép", "Only copy it";
    after_save: "Lưu vào thư mục", "Save it";
    camera_and_keys: "Camera và phím", "Camera and keys";
    not_set: "Chưa đặt", "Not set";
    not_exported: "Chưa xuất", "Not exported";
    to_edit: "Để chỉnh sửa", "To edit";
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
    from_the_middle: "Từ giữa ra", "From the middle";
    move_by_one: "Dịch một điểm", "Move by one";
    move_by_ten: "Dịch mười điểm", "Move by ten";
    press_f1: "Bấm F1 ở bất kỳ cửa sổ nào để mở lại", "Press F1 in any window to come back here";
    change_shortcuts: "Đổi phím tắt", "Change the shortcuts";
    welcome: "Chào mừng đến với Arrodes", "Welcome to Arrodes";
    check_once: "Xem qua một lần, rồi quay", "Check this once, then record";
    two_keys: "Hai phím cần nhớ", "Two keys to remember";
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
    pub fn of_length(self, length: &str) -> String {
        say!(self, "trên {length}", "of {length}")
    }

    #[must_use]
    pub fn edit_title(self, name: &str) -> String {
        say!(self, "Chỉnh sửa: {name}", "Edit: {name}")
    }

    #[must_use]
    pub fn exporting(self, part: f32) -> String {
        let part = format!("{:.0}", part * 100.0);
        say!(self, "Đang xuất, {part}%", "Exporting, {part}%")
    }

    #[must_use]
    pub fn time_left(self, seconds: u64) -> String {
        say!(
            self,
            "Còn khoảng {seconds} giây. Có thể đóng cửa sổ này",
            "About {seconds} s left. You can close the editor"
        )
    }

    #[must_use]
    pub fn exported_detail(self, size: &str) -> String {
        say!(self, "{size}, trong thư mục video", "{size}, in the folder for videos")
    }

    /// The colours for drawing, in the order in which they are offered.
    #[must_use]
    pub const fn colours(self) -> [&'static str; 9] {
        match self.0 {
            Language::Vietnamese => {
                ["Đỏ", "Vàng", "Xanh lá", "Xanh dương", "Trắng", "Đen", "Cam", "Tím", "Xanh ngọc"]
            }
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
            Deed::Pause => ("Tạm dừng, hoặc quay tiếp", "Pause, or go on"),
            Deed::Draw | Deed::Mark => return self.deed(deed),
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
        }
    }

    #[must_use]
    pub const fn tray(self) -> TrayWords {
        TrayWords {
            open: self.open_arrodes(),
            picture: self.take_picture(),
            video: self.record_or_stop(),
            moments: self.save_last_moments(),
            pause: self.pause_or_go_on(),
            library: self.library(),
            settings: self.settings(),
            quit: self.quit(),
        }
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
        }
    }
}
