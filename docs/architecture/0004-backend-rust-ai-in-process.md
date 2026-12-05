# 4. Backend Laravel Rust, AI chay trong backend

- **Trang thai**: Accepted
- **Ngay**: 2026-12-04
- **Thay the**: ADR 0002

## Boi canh

Backend PHP (Laravel 12) va AI service (FastAPI) chay thanh hai container rieng; backend goi
AI qua HTTP noi bo. Du an chua co nguoi dung that, nen day la luc doi kien truc re nhat.

## Quyet dinh

- Backend viet lai bang Laravel Rust (`apps/api`), cung endpoint va dang JSON. Mot so hanh vi
  la chep tu PHP duoc sua luc chuyen (xem lich su git nhanh `api/laravel-rust`).
- AI chay ngay trong backend: luat co dinh (`FAKE_MODE`) va Gemini qua REST. Gemini loi thi
  quay ve luat co dinh thay vi tra 503.
- Bo `apps/ai-service` va backend PHP; lich su git giu lai neu can tham khao.

## He qua

- It hon mot container va mot buoc goi mang; endpoint AI khong con lo ra khong xac thuc.
- Laravel Rust con beta (0.1.x): API framework co the doi, can theo doi khi nang cap.
- Database moi dung migration cua Rust: moi truong dang chay ban PHP phai tao lai database
  (`migrate:fresh`), va volume upload doi chu so huu (`www-data` -> `trosv`).
- Bo test Python (contract, evals) khong con; cau tra loi cua luat co dinh da duoc doi chieu
  trung khop ban Python tren 1000 dau vao truoc khi bo.
