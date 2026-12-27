# AutoClickTool

AutoClickTool ghi thao tác chuột và bàn phím rồi phát lại trên Windows. Ứng dụng viết bằng Rust, dùng giao diện tiếng Việt.

## Giao diện

![Màn hình Kịch bản với ba ô lưu kịch bản và các nút ghi, lưu, phát](docs/screenshots/kich-ban.jpeg)

<details>
<summary>Xem giao diện sáng</summary>

![AutoClickTool ở chế độ sáng với thanh tiêu đề cùng màu nền và ba nút cửa sổ](docs/screenshots/giao-dien-sang.jpeg)

</details>

<details>
<summary>Xem màn hình Tùy chỉnh</summary>

![Màn hình Tùy chỉnh với các tùy chọn ghi chuột, số vòng, tốc độ phát và thời gian chờ](docs/screenshots/tuy-chinh.jpeg)

</details>

## Tải và chạy

Tải [AutoClickTool.exe cho Windows x64](https://github.com/btanh258/AutoClickTool/releases/latest/download/AutoClickTool.exe) hoặc xem [bản phát hành mới nhất](https://github.com/btanh258/AutoClickTool/releases/latest) để tải gói ZIP. Nếu tải ZIP, hãy giải nén trước khi mở EXE.

Nếu đang dùng một bản đã cài, hãy chọn **Thoát** từ biểu tượng khay rồi thay tệp EXE. Để dùng lại thiết lập và kịch bản đã lưu, giữ tệp `AutoClickTool_config.json` cạnh EXE và giữ nguyên đường dẫn các tệp kịch bản JSON.

## Sử dụng

1. Bấm **Ghi mới**, thực hiện thao tác cần ghi, rồi bấm **F12** để dừng ghi.
2. Bấm **Lưu…** để lưu kịch bản JSON. Để mở một kịch bản, chọn tệp trong một trong ba ô ở mục **Kịch bản**, rồi bấm **Tải**.
3. Trong **Tùy chỉnh**, đặt tốc độ phát (0,5×, 1× hoặc 2×), số vòng và thời gian chờ. Chọn số vòng `0` để chạy đến khi bạn dừng.
4. Bấm **Chạy kịch bản** và chuyển sang cửa sổ đích trong thời gian chờ. Bấm **F11** hoặc dùng menu khay hệ thống để dừng phát.

Kéo thanh tiêu đề để di chuyển cửa sổ. Bấm đúp lên thanh tiêu đề để phóng to hoặc khôi phục kích thước. Khi bạn thu nhỏ hoặc đóng cửa sổ, ứng dụng vẫn chạy trong khay hệ thống. Bấm đúp biểu tượng trong khay để mở lại.

Trong **Trợ giúp**, bạn có thể kiểm tra bản mới trên GitHub hoặc bật kiểm tra tự động. Trước khi thay EXE, ứng dụng xác minh tệp tải về bằng SHA-256.

## Biên dịch

Cài Rust stable cho Windows MSVC và Visual Studio Build Tools với workload **Desktop development with C++**.

```powershell
cargo run --locked
cargo test --locked
.\build.ps1
```

Script tạo `target/release/AutoClickTool.exe` và gói ZIP theo phiên bản trong `dist`. GitHub Actions kiểm tra mã Rust, chạy kiểm thử và đóng gói trên Windows. Khi phát hành, đính kèm cả EXE và ZIP vào GitHub Release có tag khớp phiên bản trong `Cargo.toml`.
