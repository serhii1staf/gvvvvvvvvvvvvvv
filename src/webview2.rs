//! Живое веб-превью ответа ИИ прямо внутри программы (WebView2 — Edge Chromium).
//! Правая панель полноэкранного чата превращается из «подсвеченного кода» в настоящую страницу:
//! HTML/CSS/JS, который написал ИИ, исполняется как в браузере (кнопки нажимаются, анимации идут).
//!
//! Устройство:
//! - создаётся ЛЕНИВО и один раз — только когда в полноэкранном чате появляется веб-код;
//! - окно WebView2 — дочернее нашей главной hwnd, границы совпадают с телом превью-панели;
//! - при любой ошибке (нет WebView2-рантайма и т.п.) модуль запоминает неудачу, и программа
//!   продолжает показывать прежнее GDI-превью с подсветкой — ничего не падает.
//!
//! COM — однопоточный (STA), весь модуль работает строго в UI-потоке (как и вся программа).

use std::cell::{Cell, RefCell};
use std::time::Instant;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

thread_local! {
    static STATE: RefCell<Option<WebPreview>> = const { RefCell::new(None) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
    /// идёт создание окружения/контроллера (включая вложенный опрос сообщений COM)
    static IN_INIT: Cell<bool> = const { Cell::new(false) };
    static LAST_ERR: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct WebPreview {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    /// что сейчас открыто (полный HTML); пусто — ещё ничего не открывали
    last_doc: String,
    /// последние границы дочернего окна (физические пиксели)
    last_bounds: (i32, i32, i32, i32),
    visible: bool,
    last_nav: Instant,
}

fn wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// Идёт вложенный опрос сообщений из-за создания WebView2: оконная процедура должна
/// в это время ничего не делать, кроме DefWindowProc (иначе реэнтерабельная перерисовка).
pub fn in_init() -> bool {
    IN_INIT.with(|c| c.get())
}

/// WebView2 успешно создан и сейчас показан.
pub fn active_visible() -> bool {
    STATE.with(|s| s.borrow().as_ref().map(|w| w.visible).unwrap_or(false))
}

/// Текст ошибки последней неудачной попытки (для одной честной заметки в чате).
pub fn last_error() -> Option<String> {
    LAST_ERR.with(|e| e.borrow().clone())
}

fn set_err(msg: String) {
    LAST_ERR.with(|e| *e.borrow_mut() = Some(msg));
}

/// Скрыть превью (ушли из полноэкранного режима / кода нет / код не веб).
pub fn hide() {
    STATE.with(|s| {
        if let Some(w) = s.borrow_mut().as_mut() {
            if w.visible {
                unsafe {
                    let _ = w.controller.SetIsVisible(false);
                }
                w.visible = false;
            }
        }
    });
}

/// Главная точка входа: вызывать каждый тик UI-таймера.
/// `bounds` — тело превью-панели в физических пикселях относительно клиентской области окна;
/// `doc` — полный HTML документ для показа (только когда код ИИ — веб).
pub fn sync(hwnd: isize, bounds: Option<[i32; 4]>, doc: Option<&str>) {
    let Some(b) = bounds else {
        hide();
        return;
    };
    let Some(doc) = doc else {
        hide();
        return;
    };
    if FAILED.with(|f| f.get()) {
        return;
    }
    if doc.len() > 1_000_000 {
        return; // документ слишком большой — пусть останется подсвеченный код
    }

    // создаём при первом обращении (один раз; при ошибке больше не пробуем)
    let created = STATE.with(|s| s.borrow().is_some());
    if !created {
        if let Err(e) = create(hwnd, b) {
            set_err(e);
            FAILED.with(|f| f.set(true));
            return;
        }
    }

    STATE.with(|s| {
        let mut borrow = s.borrow_mut();
        let Some(w) = borrow.as_mut() else { return };
        // границы
        if w.last_bounds != (b[0], b[1], b[2], b[3]) {
            let r = RECT { left: b[0], top: b[1], right: b[2], bottom: b[3] };
            unsafe {
                let _ = w.controller.SetBounds(r);
            }
            w.last_bounds = (b[0], b[1], b[2], b[3]);
        }
        if !w.visible {
            unsafe {
                let _ = w.controller.SetIsVisible(true);
            }
            w.visible = true;
        }
        // документ — не чаще, чем раз в 700 мс (ИИ «дописывает» код по мере печати)
        if w.last_doc != doc && w.last_nav.elapsed().as_millis() >= 700 {
            let wide_doc = wide(doc);
            unsafe {
                match w.webview.NavigateToString(PCWSTR(wide_doc.as_ptr())) {
                    Ok(()) => {
                        w.last_doc = doc.to_string();
                        w.last_nav = Instant::now();
                    }
                    Err(e) => set_err(format!("{e}")),
                }
            }
        }
    });
}

/// Создать окружение: сначала с папкой данных в %LOCALAPPDATA% (EXE может лежать в
/// защищённой папке), при неудаче — вариант по умолчанию.
fn try_create_environment(user_data: Option<String>) -> std::result::Result<ICoreWebView2Environment, webview2_com::Error> {
    let (tx, rx) = std::sync::mpsc::channel();
    let wide_dir = user_data.as_deref().map(wide);
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            match &wide_dir {
                Some(dir) => CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    PCWSTR(dir.as_ptr()),
                    None::<&ICoreWebView2EnvironmentOptions>,
                    &handler,
                )
                .map_err(webview2_com::Error::WindowsError),
                None => CreateCoreWebView2Environment(&handler).map_err(webview2_com::Error::WindowsError),
            }
        }),
        Box::new(move |error_code, environment| {
            error_code?;
            tx.send(environment.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .expect("webview2: send environment");
            Ok(())
        }),
    )?;
    rx.recv()
        .map_err(|_| webview2_com::Error::SendError)?
        .map_err(webview2_com::Error::WindowsError)
}

fn create(hwnd: isize, b: [i32; 4]) -> std::result::Result<(), String> {
    // COM-потоковая модель: отдельная квартира (STA), иначе WebView2 не работает
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // уже инициализировано — не страшно
    }

    let user_data = std::env::var("LOCALAPPDATA").ok().and_then(|d| {
        let p = format!("{d}\\AutoClicker\\WebView2");
        std::fs::create_dir_all(&p).ok().map(|_| p)
    });

    IN_INIT.with(|c| c.set(true));
    let result = (|| -> std::result::Result<WebPreview, String> {
        let environment = match try_create_environment(user_data) {
            Ok(e) => e,
            Err(e1) => try_create_environment(None).map_err(|e2| format!("{e1}; повторно по умолчанию: {e2}"))?,
        };

        // контроллер
        let parent = HWND(hwnd as *mut core::ffi::c_void);
        let (tx, rx) = std::sync::mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                environment
                    .CreateCoreWebView2Controller(parent, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error_code, controller| {
                error_code?;
                tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                    .expect("webview2: send controller");
                Ok(())
            }),
        )
        .map_err(|e| e.to_string())?;
        let controller = rx
            .recv()
            .map_err(|_| "webview2: канал контроллера закрыт".to_string())?
            .map_err(|e| e.to_string())?;

        let r = RECT { left: b[0], top: b[1], right: b[2], bottom: b[3] };
        unsafe {
            controller.SetBounds(r).map_err(|e| e.to_string())?;
            controller.SetIsVisible(true).map_err(|e| e.to_string())?;
        }

        let webview = unsafe { controller.CoreWebView2().map_err(|e| e.to_string())? };
        // прячем системные штуки Chromium — панель должна выглядеть как часть программы
        unsafe {
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
                let _ = settings.SetAreDevToolsEnabled(false);
                let _ = settings.SetIsZoomControlEnabled(false);
                let _ = settings.SetIsStatusBarEnabled(false);
            }
        }

        Ok(WebPreview {
            controller,
            webview,
            last_doc: String::new(),
            last_bounds: (b[0], b[1], b[2], b[3]),
            visible: true,
            last_nav: Instant::now() - std::time::Duration::from_secs(10),
        })
    })();
    IN_INIT.with(|c| c.set(false));

    match result {
        Ok(w) => {
            STATE.with(|s| *s.borrow_mut() = Some(w));
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// Доступ к созданному WebView (для самотеста): свежая ссылка с AddRef.
fn webview_clone() -> Option<ICoreWebView2> {
    STATE.with(|s| s.borrow().as_ref().map(|w| w.webview.clone()))
}

/// Проверка в CI: `AutoClicker.exe --webview-test out.txt`.
/// Создаёт скрытое окно, поднимает WebView2 (окружение → контроллер → навигация на
/// тестовую HTML-страницу), ждёт NavigationCompleted до 20 с и пишет OK/FAIL в файл.
pub fn self_test(out_path: &str) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    unsafe extern "system" fn test_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let done = Arc::new(AtomicBool::new(false));

    let result = (|| -> std::result::Result<String, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        // скрытое окно-родитель
        let hinst = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
        let hinst_i: windows::Win32::Foundation::HINSTANCE = hinst.into();
        let cls = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(test_wnd_proc),
            hInstance: hinst_i,
            lpszClassName: w!("AutoClickerWebView2Test"),
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&cls);
        }
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("AutoClickerWebView2Test"),
                w!("webview2-test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                480,
                320,
                None,
                None,
                Some(hinst_i),
                None,
            )
            .map_err(|e| e.to_string())?
        };

        create(parent.0 as isize, [0, 0, 480, 320])?;
        let webview = webview_clone().ok_or_else(|| "WebView2 не создался".to_string())?;

        // ждём NavigationCompleted
        let done2 = done.clone();
        let handler = NavigationCompletedEventHandler::create(Box::new(move |_sender, _args| {
            done2.store(true, Ordering::SeqCst);
            Ok(())
        }));
        let mut token = 0i64;
        unsafe {
            webview
                .add_NavigationCompleted(&handler, &mut token)
                .map_err(|e| e.to_string())?;
            let html = wide("<!doctype html><html><head><meta charset=\"utf-8\"><title>t</title></head><body><h1>WEBVIEW2-CI-OK</h1></body></html>");
            webview.NavigateToString(PCWSTR(html.as_ptr())).map_err(|e| e.to_string())?;
        }

        // цикл сообщений до навигации (или таймаут 20 с)
        let start = Instant::now();
        let mut msg = MSG::default();
        let navigated = loop {
            if done.load(Ordering::SeqCst) {
                break true;
            }
            if start.elapsed() > Duration::from_secs(20) {
                break false;
            }
            unsafe {
                if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break false;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        unsafe {
            let _ = DestroyWindow(parent);
        }
        if !navigated {
            return Err("NavigationCompleted не пришёл за 20 с".to_string());
        }
        Ok(format!("среда + контроллер + навигация ок ({} мс)", start.elapsed().as_millis()))
    })();

    let line = match &result {
        Ok(m) => format!("OK {m}"),
        Err(e) => format!("FAIL {e}"),
    };
    let _ = std::fs::write(out_path, &line);
    if result.is_err() {
        std::process::exit(1);
    }
}
