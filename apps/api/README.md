# TROSV API

Backend viết bằng [Laravel Rust](https://github.com/laravel/rust) (beta, 0.1.x): REST API, Reverb (tin nhắn thời gian thực), lịch dọn token và AI.

```bash
cp .env.example .env            # cần database rental (user rental/rental)
cargo run -- key:generate
cargo run -- migrate --force
cargo run -- db:seed --force    # tài khoản và 22 phòng mẫu
cargo run                       # http://localhost:8000
cargo run -- reverb:start       # tin nhắn thời gian thực (BROADCAST_CONNECTION=reverb)
cargo run -- schedule:work      # dọn token hết hạn
cargo test   # needs DATABASE_URL, with a user that may create databases
```

Chạy lệnh từ thư mục này: server đọc `storage/` và `database/seeders/` theo đường dẫn tương đối.

AI (gợi ý bạn ở ghép, tư vấn giá, khu vực, chat, viết mô tả) chạy ngay trong server, không có service AI riêng. Mặc định `FAKE_MODE=true` trả lời bằng luật cố định; đặt `FAKE_MODE=false` và `GEMINI_API_KEY` để dùng Gemini, lỗi thì tự quay về luật cố định. `resources/knowledge.md` là kiến thức nền cho chatbot.

Kiểm tra như CI: `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings` (0 cảnh báo), `cargo test`.
