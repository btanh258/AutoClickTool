# AutoClickTool

AutoClickTool ghi thao tác chuột và bàn phím rồi phát lại trên Windows. Ứng dụng viết bằng Rust, có giao diện tiếng Việt và chạy trực tiếp từ tệp EXE.

[Tải EXE cho Windows x64](https://github.com/btanh258/AutoClickTool/releases/latest/download/AutoClickTool.exe) · [Tải ZIP và xem ghi chú phát hành](https://github.com/btanh258/AutoClickTool/releases/latest)

## Giao diện

AutoClickTool dùng giao diện sáng hoặc tối theo Windows. Bấm vào ảnh để xem ở kích thước đầy đủ.

| Chế độ sáng | Chế độ tối |
| :---: | :---: |
| [![Kịch bản ở chế độ sáng](docs/screenshots/kich-ban-sang.png)](docs/screenshots/kich-ban-sang.png) | [![Kịch bản ở chế độ tối](docs/screenshots/kich-ban-toi.png)](docs/screenshots/kich-ban-toi.png) |
| [![Tùy chỉnh ghi và phát ở chế độ sáng](docs/screenshots/tuy-chinh-sang.png)](docs/screenshots/tuy-chinh-sang.png) | [![Tùy chỉnh ghi và phát ở chế độ tối](docs/screenshots/tuy-chinh-toi.png)](docs/screenshots/tuy-chinh-toi.png) |

## Chạy và cập nhật bản portable

Đặt `AutoClickTool.exe` trong thư mục bạn có quyền ghi rồi mở tệp. Nếu tải ZIP, hãy giải nén trước khi chạy.

Để cập nhật, chọn **Trợ giúp → Kiểm tra cập nhật → Tải và cài đặt**. Ứng dụng kiểm tra SHA-256, thay tệp EXE tại chỗ rồi mở lại bản mới. Tên tệp, cấu hình và kịch bản đã lưu vẫn được giữ nguyên.

Nếu cập nhật thủ công, chọn **Thoát** từ biểu tượng khay rồi thay tệp EXE. Giữ `AutoClickTool_config.json` cạnh EXE và giữ nguyên đường dẫn đến các tệp kịch bản JSON.

## Sử dụng

1. Bấm **Ghi mới**, thực hiện thao tác cần ghi, rồi bấm **F12** để dừng ghi.
2. Bấm **Lưu…** để lưu kịch bản JSON. Để mở một kịch bản, chọn tệp trong một trong ba ô ở mục **Kịch bản**, rồi bấm **Tải**.
3. Trong **Tùy chỉnh**, đặt tốc độ phát (0,5×, 1× hoặc 2×), số vòng và thời gian chờ. Chọn số vòng `0` để chạy đến khi bạn dừng.
4. Bấm **Chạy kịch bản** và chuyển sang cửa sổ đích trong thời gian chờ. Bấm **F11** hoặc dùng menu khay hệ thống để dừng phát.

Kéo thanh tiêu đề để di chuyển cửa sổ. Bấm đúp lên thanh tiêu đề để phóng to hoặc khôi phục kích thước. Khi bạn thu nhỏ hoặc đóng cửa sổ, ứng dụng vẫn chạy trong khay hệ thống. Bấm đúp biểu tượng trong khay để mở lại.

## Biên dịch

Cài Rust stable cho Windows MSVC và Visual Studio Build Tools với workload **Desktop development with C++**.

```powershell
cargo run --locked
cargo test --locked
.\build.ps1
```

Script tạo `target/release/AutoClickTool.exe` và gói ZIP theo phiên bản trong `dist`. GitHub Actions kiểm tra mã Rust, chạy kiểm thử và đóng gói trên Windows. Khi phát hành, đính kèm cả EXE và ZIP vào GitHub Release có tag khớp phiên bản trong `Cargo.toml`.
