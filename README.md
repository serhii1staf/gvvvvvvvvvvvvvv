# Автокликер · Rust + Win32

Консольный автокликер для Windows: клик каждые 1–5000 мс, пока ты держишь горячую клавишу.
Без Electron, без браузера, без внешних крейтов в рантайме.

## ⬇ Скачать готовую программу

**[AutoClicker.exe — последняя версия](https://github.com/serhii1staf/gvvvvvvvvvvvvvv/releases/latest/download/AutoClicker.exe)**
· [все релизы](https://github.com/serhii1staf/gvvvvvvvvvvvvvv/releases)

Установка не нужна: скачал и запустил. Windows 10/11 x64.

## Как пользоваться

| Пункт | Действие |
|---|---|
| `[1]` | Интервал, 1–5000 мс |
| `[2]` | Горячая клавиша (F5–F10, Ctrl, Alt, пробел, кнопка мыши 5) |
| `[3]` | Режим: клики или удержание ЛКМ |
| `[4]` | Проверка: 5 секунд кликов без клавиши |
| `[5]` | **Запуск** — держи выбранную клавишу (по умолчанию **F6**) |
| `ESC` | Стоп |

SmartScreen может предупредить о неподписанном exe: «Подробнее» → «Выполнить в любом случае».
Чтобы кликать по окнам, запущенным от администратора, запусти автокликер тоже от администратора.

## Сборка из исходников

```powershell
cargo build --release
# -> target\release\AutoClicker.exe
```

Или без Cargo, одним файлом (без иконки): `rustc --edition 2021 -O src/main.rs -o AutoClicker.exe`

## Релизы

Каждый пуш собирает exe в GitHub Actions (`.github/workflows/release.yml`) на `windows-latest`.
Чтобы выпустить новую версию — подними `version` в `Cargo.toml`: workflow сам создаст релиз `vX.Y.Z`
и приложит `AutoClicker.exe`, zip и `SHA256SUMS.txt`.

Сайт-описание — `index.html` (GitHub Pages).
