use anyhow::{Context as _, Result, bail};
use futures::{StreamExt, channel::mpsc};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, Hitbox, HitboxBehavior, Pixels,
    Subscription, Task, Window, canvas,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(target_os = "linux")]
use std::cell::Cell;
use std::{cell::RefCell, rc::Rc};
use ui::{Tooltip, prelude::*};
use ui_input::InputField;
use util::ResultExt;
use workspace::{
    Workspace,
    dock::DockPosition,
    workbench_tools::{ToolView, ToolViewKind, tool_empty_state},
};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, WebContext, WebView, WebViewBuilder,
};

struct PreviewParent(RawWindowHandle);

fn embedding_problem(handle: RawWindowHandle) -> Option<&'static str> {
    match handle {
        RawWindowHandle::Win32(_)
        | RawWindowHandle::AppKit(_)
        | RawWindowHandle::Xlib(_)
        | RawWindowHandle::Xcb(_) => None,
        RawWindowHandle::Wayland(_) => Some(
            "Embedded preview on Linux requires an X11 session. Use Open in Browser on Wayland.",
        ),
        _ => Some("Embedded preview is unavailable in this window. Use Open in Browser."),
    }
}

impl HasWindowHandle for PreviewParent {
    fn window_handle(
        &self,
    ) -> std::result::Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError>
    {
        let handle = if let RawWindowHandle::Xcb(handle) = self.0 {
            // XCB and Xlib refer to the same server-side XID. Wry's GTK backend
            // accepts Xlib handles; GPUI uses XCB to own the actual parent window.
            let handle = raw_window_handle::XlibWindowHandle::new(handle.window.get().into());
            RawWindowHandle::Xlib(handle)
        } else {
            self.0
        };
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle) })
    }
}

#[cfg(target_os = "linux")]
struct GtkEventLoop {
    visible_surfaces: Rc<Cell<usize>>,
    _task: Task<()>,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct GtkPollInterval {
    idle_ticks: u8,
}

#[cfg(any(target_os = "linux", test))]
impl GtkPollInterval {
    fn next(&mut self, visible: bool, processed_events: bool) -> std::time::Duration {
        if !visible {
            self.idle_ticks = 0;
            return std::time::Duration::from_millis(200);
        }
        self.idle_ticks = if processed_events {
            0
        } else {
            self.idle_ticks.saturating_add(1)
        };
        std::time::Duration::from_millis(if self.idle_ticks >= 8 { 100 } else { 16 })
    }
}

#[cfg(target_os = "linux")]
impl GtkEventLoop {
    fn acquire(cx: &mut App) -> Rc<Self> {
        thread_local! {
            static EVENT_LOOP: RefCell<std::rc::Weak<GtkEventLoop>> = RefCell::new(std::rc::Weak::new());
        }
        EVENT_LOOP.with(|shared| {
            if let Some(runtime) = shared.borrow().upgrade() {
                return runtime;
            }
            let visible_surfaces = Rc::new(Cell::new(0));
            let visible_count = visible_surfaces.clone();
            let runtime = Rc::new(Self {
                visible_surfaces,
                _task: cx.spawn(async move |cx| {
                    let mut interval = GtkPollInterval::default();
                    loop {
                        let mut processed_events = false;
                        for _ in 0..32 {
                            if !gtk::events_pending() {
                                break;
                            }
                            gtk::main_iteration_do(false);
                            processed_events = true;
                        }
                        cx.background_executor()
                            .timer(interval.next(visible_count.get() > 0, processed_events))
                            .await;
                    }
                }),
            });
            *shared.borrow_mut() = Rc::downgrade(&runtime);
            runtime
        })
    }
}

struct PreviewKind;
impl ToolViewKind for PreviewKind {
    const NAME: &'static str = "Preview";
    const ICON: IconName = IconName::Eye;
}

pub fn register(workspace: &mut Workspace) {
    workspace.register_tool_factory(
        PreviewKind::NAME,
        PreviewKind::NAME,
        PreviewKind::ICON,
        &[
            DockPosition::Left,
            DockPosition::Bottom,
            DockPosition::Right,
        ],
        |workspace, id, position, activate, window, cx| {
            window.spawn(cx, async move |cx| {
                workspace.update_in(cx, |workspace, window, cx| {
                    let view = cx.new(|cx| WebPreview::new(window, cx));
                    let panel = cx.new(|cx| ToolView::<PreviewKind>::new(view, position, cx));
                    workspace.add_tool_panel(panel, id, position, activate, window, cx)
                })?
            })
        },
    );
}

fn preview_url(input: &str) -> Result<String> {
    let input = input.trim();
    anyhow::ensure!(
        !input.is_empty(),
        "Enter a web address, for example http://localhost:5173"
    );
    let address = if input.contains("://") || input.starts_with("about:") {
        input.to_owned()
    } else if input.starts_with("localhost:")
        || input.starts_with("127.0.0.1:")
        || input.starts_with("[::1]:")
    {
        format!("http://{input}")
    } else if input.contains(':') {
        bail!("Preview supports HTTP and HTTPS addresses");
    } else {
        format!("http://{input}")
    };
    let url = url::Url::parse(&address).context("Enter a valid web address")?;
    anyhow::ensure!(
        allowed_navigation(url.as_str()),
        "Preview supports HTTP and HTTPS addresses"
    );
    anyhow::ensure!(
        url.username().is_empty() && url.password().is_none(),
        "Enter credentials on the website, not in its address"
    );
    Ok(url.into())
}

fn allowed_navigation(address: &str) -> bool {
    address == "about:blank"
        || url::Url::parse(address)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

enum BrowserEvent {
    Loading(String),
    Loaded(String),
    Navigate(String),
    Error(String),
    Notice(String),
}

fn send_event(sender: &mpsc::UnboundedSender<BrowserEvent>, event: BrowserEvent) {
    // A late native callback after closing the tool is expected.
    if let Err(error) = sender.unbounded_send(event) {
        if !error.is_disconnected() {
            log::warn!("Web preview event delivery failed: {error}");
        }
    }
}

#[derive(Default)]
struct NativeSurface {
    webview: Option<WebView>,
    context: Option<WebContext>,
    hitbox: Option<Hitbox>,
    bounds: Option<Bounds<Pixels>>,
    scale_factor: f32,
    visible: bool,
    suppressed: bool,
    #[cfg(target_os = "linux")]
    gtk_loop: Option<Rc<GtkEventLoop>>,
}

impl NativeSurface {
    fn sync(&mut self, window: &Window, cx: &App) -> Result<()> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        let bounds = if self.suppressed || cx.has_active_drag() {
            None
        } else {
            self.hitbox
                .as_ref()
                .and_then(|hitbox| window.native_surface_bounds(hitbox))
        };
        if let Some(bounds) = bounds {
            if self.bounds != Some(bounds) || self.scale_factor != window.scale_factor() {
                webview.set_bounds(wry::Rect {
                    position: wry::dpi::LogicalPosition::new(
                        f64::from(bounds.origin.x),
                        f64::from(bounds.origin.y),
                    )
                    .into(),
                    size: wry::dpi::LogicalSize::new(
                        f64::from(bounds.size.width),
                        f64::from(bounds.size.height),
                    )
                    .into(),
                })?;
                self.bounds = Some(bounds);
                self.scale_factor = window.scale_factor();
            }
        }
        let visible = bounds.is_some();
        if self.visible != visible {
            webview.set_visible(visible)?;
            self.update_visibility(visible);
        }
        Ok(())
    }

    fn update_visibility(&mut self, visible: bool) {
        #[cfg(target_os = "linux")]
        if self.visible != visible
            && let Some(runtime) = &self.gtk_loop
        {
            let count = runtime.visible_surfaces.get();
            runtime.visible_surfaces.set(if visible {
                count + 1
            } else {
                count.saturating_sub(1)
            });
        }
        self.visible = visible;
    }

    fn release(&mut self) {
        self.update_visibility(false);
        self.webview = None;
        self.context = None;
        self.bounds = None;
        #[cfg(target_os = "linux")]
        {
            self.gtk_loop = None;
        }
    }
}

impl Drop for NativeSurface {
    fn drop(&mut self) {
        self.release();
    }
}

struct WebPreview {
    address: Entity<InputField>,
    surface: Rc<RefCell<NativeSurface>>,
    sender: mpsc::UnboundedSender<BrowserEvent>,
    loading: bool,
    creating: bool,
    error: Option<String>,
    embedding_problem: Option<&'static str>,
    notice: Option<String>,
    current_url: Option<String>,
    submitted_address: Option<String>,
    displayed_address: String,
    can_go_back: bool,
    can_go_forward: bool,
    _creation: Option<Task<()>>,
    _events: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl WebPreview {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = cx.new(|cx| {
            let input =
                InputField::new(window, cx, "http://localhost:5173").label_min_width(px(0.));
            input.set_text("http://localhost", window, cx);
            input
        });
        let surface = Rc::new(RefCell::new(NativeSurface::default()));
        let (sender, mut receiver) = mpsc::unbounded();
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = receiver.next().await {
                if this
                    .update_in(cx, |this, window, cx| this.handle_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let weak_surface = Rc::downgrade(&surface);
        let error_sender = sender.clone();
        let frame = window.observe_frame(move |window, cx| {
            if let Some(surface) = weak_surface.upgrade() {
                let mut surface = surface.borrow_mut();
                if let Err(error) = surface.sync(window, cx) {
                    surface.release();
                    send_event(
                        &error_sender,
                        BrowserEvent::Error(format!("Cannot display preview: {error}")),
                    );
                }
            }
        });
        let weak_surface = Rc::downgrade(&surface);
        let visibility_sender = sender.clone();
        let visibility = window.observe_window_visibility(move |_, window, cx| {
            if let Some(surface) = weak_surface.upgrade() {
                if let Err(error) = surface.borrow_mut().sync(window, cx) {
                    send_event(
                        &visibility_sender,
                        BrowserEvent::Error(format!("Cannot update preview visibility: {error}")),
                    );
                }
            }
        });
        Self {
            address,
            surface,
            sender,
            loading: false,
            creating: false,
            error: None,
            embedding_problem: HasWindowHandle::window_handle(window)
                .ok()
                .and_then(|handle| embedding_problem(handle.as_raw())),
            notice: None,
            current_url: None,
            submitted_address: None,
            displayed_address: "http://localhost".into(),
            can_go_back: false,
            can_go_forward: false,
            _creation: None,
            _events: events,
            _subscriptions: vec![frame, visibility],
        }
    }

    fn handle_event(&mut self, event: BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            BrowserEvent::Navigate(address) => {
                self.address
                    .update(cx, |input, cx| input.set_text(&address, window, cx));
                self.navigate(window, cx);
                return;
            }
            BrowserEvent::Loading(address) => {
                self.loading = true;
                self.error = None;
                self.notice = None;
                self.current_url = Some(address);
            }
            BrowserEvent::Loaded(address) => {
                self.loading = false;
                self.current_url = Some(address.clone());
                // Native page focus does not clear GPUI's input focus. Compare the
                // text instead so history updates the URL without replacing a draft.
                if self.address.read(cx).text(cx).as_str() == self.displayed_address {
                    self.address
                        .update(cx, |input, cx| input.set_text(&address, window, cx));
                    self.displayed_address = address;
                }
            }
            BrowserEvent::Error(error) => {
                self.loading = false;
                self.error = Some(error);
            }
            BrowserEvent::Notice(notice) => self.notice = Some(notice),
        }
        if let Some(browser) = &self.surface.borrow().webview {
            self.can_go_back = browser.can_go_back().log_err().unwrap_or(false);
            self.can_go_forward = browser.can_go_forward().log_err().unwrap_or(false);
        }
        cx.notify();
    }

    fn navigate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.embedding_problem.is_some() {
            return;
        }
        let address = match preview_url(&self.address.read(cx).text(cx)) {
            Ok(address) => address,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.error = None;
        self.notice = None;
        self.loading = true;
        self.current_url = Some(address.clone());
        self.submitted_address = Some(address.clone());
        self.displayed_address = address.clone();
        self.address
            .update(cx, |input, cx| input.set_text(&address, window, cx));
        if let Some(browser) = &self.surface.borrow().webview {
            if let Err(error) = browser.load_url(&address) {
                self.error = Some(error.to_string());
                self.loading = false;
            }
        } else if !self.creating {
            self.creating = true;
            let sender = self.sender.clone();
            self._creation = Some(cx.spawn_in(window, async move |this, cx| {
                // WebView2 creation pumps native messages. Even a deferred App update
                // holds the AppCell borrow, so native creation must run outside updates.
                let result = match cx.update(|window, _| {
                    HasWindowHandle::window_handle(window)
                        .map(|handle| PreviewParent(handle.as_raw()))
                }) {
                    Ok(Ok(parent)) => Self::create_browser(&parent, &address, &sender),
                    Ok(Err(error)) => Err(error.into()),
                    Err(_) => return,
                };
                this.update_in(cx, |this, _, cx| {
                    this.creating = false;
                    match result {
                        Ok((browser, context)) => {
                            if let Some(latest) = this
                                .submitted_address
                                .as_ref()
                                .filter(|latest| *latest != &address)
                            {
                                if let Err(error) = browser.load_url(latest) {
                                    this.error = Some(error.to_string());
                                    this.loading = false;
                                }
                            }
                            let mut surface = this.surface.borrow_mut();
                            surface.context = Some(context);
                            surface.webview = Some(browser);
                            surface.bounds = None;
                            #[cfg(target_os = "linux")]
                            {
                                surface.gtk_loop = Some(GtkEventLoop::acquire(cx));
                            }
                        }
                        Err(error) => {
                            this.error = Some(format!("Cannot start web preview: {error:#}"));
                            this.loading = false;
                        }
                    }
                    cx.notify();
                })
                .log_err();
            }));
        }
        cx.notify();
    }

    fn create_browser(
        parent: &PreviewParent,
        address: &str,
        sender: &mpsc::UnboundedSender<BrowserEvent>,
    ) -> Result<(WebView, WebContext)> {
        if let Some(problem) = embedding_problem(parent.0) {
            bail!("{problem}");
        }
        #[cfg(target_os = "linux")]
        {
            if !gtk::is_initialized() {
                gtk::gdk::set_allowed_backends("x11");
            }
            gtk::init().context("Cannot initialize WebKitGTK")?;
        }
        let mut context = WebContext::new(Some(paths::data_dir().join("web-preview")));
        let navigation_sender = sender.clone();
        let load_sender = sender.clone();
        let popup_sender = sender.clone();
        let download_sender = sender.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(address)
            .with_visible(false)
            .with_focused(false)
            .with_autoplay(false)
            .with_navigation_handler(move |address| {
                let allowed = allowed_navigation(&address);
                if !allowed {
                    send_event(
                        &navigation_sender,
                        BrowserEvent::Notice(
                            "This address cannot be opened in Preview. Use an HTTP or HTTPS URL."
                                .into(),
                        ),
                    );
                }
                allowed
            })
            .with_on_page_load_handler(move |event, address| {
                send_event(
                    &load_sender,
                    match event {
                        PageLoadEvent::Started => BrowserEvent::Loading(address),
                        PageLoadEvent::Finished => BrowserEvent::Loaded(address),
                    },
                );
            })
            .with_new_window_req_handler(move |address, _| {
                if allowed_navigation(&address) {
                    send_event(&popup_sender, BrowserEvent::Navigate(address));
                }
                NewWindowResponse::Deny
            })
            .with_permission_handler(|_| PermissionResponse::Default)
            .with_download_started_handler(move |_, _| {
                send_event(
                    &download_sender,
                    BrowserEvent::Notice(
                        "To download this file, open the page in your browser.".into(),
                    ),
                );
                false
            });
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            // Override Wry's default arguments to retain the runtime's security defaults.
            builder.with_additional_browser_args("--autoplay-policy=user-gesture-required")
        };
        #[cfg(target_os = "macos")]
        let builder = {
            use wry::WebViewBuilderExtDarwin;
            let sender = sender.clone();
            builder.with_on_web_content_process_terminate_handler(move || {
                send_event(
                    &sender,
                    BrowserEvent::Error("The browser process stopped. Reload to reconnect.".into()),
                );
            })
        };
        let browser = builder.build_as_child(parent)
            .context("Check that the system web runtime is installed (WebView2 on Windows, WebKitGTK 4.1 on Linux)")?;
        #[cfg(windows)]
        observe_browser_errors(&browser, sender)?;
        Ok((browser, context))
    }

    fn browser_action(&mut self, action: fn(&WebView) -> wry::Result<()>, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        if let Some(browser) = &self.surface.borrow().webview {
            if let Err(error) = action(browser) {
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn open_in_browser(&mut self, cx: &mut Context<Self>) {
        match preview_url(&self.address.read(cx).text(cx)) {
            Ok(address) => {
                self.error = None;
                cx.open_url(&address);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }
}

#[cfg(windows)]
fn observe_browser_errors(
    browser: &WebView,
    sender: &mpsc::UnboundedSender<BrowserEvent>,
) -> Result<()> {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
        NavigationCompletedEventHandler, ProcessFailedEventHandler,
    };
    use wry::WebViewExtWindows;
    // WebView2 retains these handlers until its controller closes. They own only
    // channel senders, never the view/controller, so closing a tool cannot create a cycle.
    unsafe {
        let core = browser.controller().CoreWebView2()?;
        let failed_sender = sender.clone();
        let mut token = 0;
        core.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, arguments| {
            if let Some(arguments) = arguments {
                let mut success = Default::default();
                arguments.IsSuccess(&mut success)?;
                if !success.as_bool() {
                        let mut status = Default::default();
                        arguments.WebErrorStatus(&mut status)?;
                        if status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                            return Ok(());
                        }
                    send_event(&failed_sender, BrowserEvent::Error("The page could not be loaded. Check the address and that your development server is running, then Reload.".into()));
                }
            }
            Ok(())
        })), &mut token)?;
        let sender = sender.clone();
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                send_event(
                    &sender,
                    BrowserEvent::Error("The browser process stopped. Reload to reconnect.".into()),
                );
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

impl Focusable for WebPreview {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.address.focus_handle(cx)
    }
}

impl Render for WebPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loaded = self.surface.borrow().webview.is_some();
        self.surface.borrow_mut().suppressed = self.error.is_some();
        let surface = self.surface.clone();
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.address.focus_handle(cx))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter"
                    && this.address.focus_handle(cx).contains_focused(window, cx)
                {
                    this.navigate(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .gap_1()
                    .p_1()
                    .flex_none()
                    .min_w_0()
                    .child(
                        IconButton::new("preview-back", IconName::ArrowLeft)
                            .disabled(!self.can_go_back)
                            .tooltip(Tooltip::localized("Back"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser_action(WebView::go_back, cx)
                            })),
                    )
                    .child(
                        IconButton::new("preview-forward", IconName::ArrowRight)
                            .disabled(!self.can_go_forward)
                            .tooltip(Tooltip::localized("Forward"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browser_action(WebView::go_forward, cx)
                            })),
                    )
                    .child(div().flex_1().min_w_0().child(self.address.clone()))
                    .child(
                        IconButton::new("preview-reload", IconName::ArrowCircle)
                            .disabled(self.embedding_problem.is_some())
                            .tooltip(Tooltip::localized(if loaded {
                                "Reload"
                            } else {
                                "Load preview"
                            }))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.surface.borrow().webview.is_some() {
                                    this.browser_action(WebView::reload, cx);
                                } else {
                                    this.navigate(window, cx);
                                }
                            })),
                    )
                    .child(
                        IconButton::new("preview-open-browser", IconName::ArrowUpRight)
                            .tooltip(Tooltip::localized("Open in Browser"))
                            .on_click(cx.listener(|this, _, _, cx| this.open_in_browser(cx))),
                    ),
            )
            .when(self.loading, |this| {
                this.child(
                    Label::new(gpui::i18n::translate(
                        cx,
                        if self.creating {
                            "Starting browser…"
                        } else {
                            "Loading…"
                        },
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
            })
            .when_some(self.notice.clone(), |this, notice| {
                this.child(
                    div().px_2().child(
                        Label::new(notice)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .relative()
                    .overflow_hidden()
                    .when_some(self.error.clone(), |this, error| {
                        this.child(tool_empty_state(
                            IconName::Eye,
                            gpui::i18n::translate(cx, "Preview unavailable"),
                            error,
                            self.embedding_problem.is_none().then(|| {
                                Button::new("preview-retry", gpui::i18n::translate(cx, "Reload"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.surface.borrow_mut().release();
                                        this.navigate(window, cx);
                                    }))
                                    .into_any_element()
                            }),
                        ))
                    })
                    .when_some(
                        self.embedding_problem.filter(|_| self.error.is_none()),
                        |this, problem| {
                            this.child(tool_empty_state(
                                IconName::Eye,
                                gpui::i18n::translate(cx, "Preview unavailable"),
                                gpui::i18n::translate(cx, problem),
                                Some(
                                    Button::new(
                                        "preview-external",
                                        gpui::i18n::translate(cx, "Open in Browser"),
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.open_in_browser(cx)),
                                    )
                                    .into_any_element(),
                                ),
                            ))
                        },
                    )
                    .when(
                        self.error.is_none() && self.embedding_problem.is_none() && !loaded,
                        |this| {
                            this.child(tool_empty_state(
                            IconName::Eye,
                            gpui::i18n::translate(cx, "Preview"),
                            gpui::i18n::translate(
                                cx,
                                "Enter a web address and press Enter to preview your application",
                            ),
                            None,
                        ))
                        },
                    )
                    .when(loaded && self.error.is_none(), |this| {
                        this.child(
                            canvas(
                                move |bounds, window, _| {
                                    surface.borrow_mut().hitbox =
                                        Some(window.insert_hitbox(bounds, HitboxBehavior::Normal));
                                },
                                |_, _, _, _| {},
                            )
                            .size_full(),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fleet_preview_normalizes_local_addresses() {
        assert_eq!(
            preview_url(" localhost:5173/app ").expect("local address"),
            "http://localhost:5173/app"
        );
        assert_eq!(
            preview_url("[::1]:3000").expect("ipv6"),
            "http://[::1]:3000/"
        );
        assert_eq!(
            preview_url("https://example.com/a").expect("https"),
            "https://example.com/a"
        );
        assert_eq!(
            preview_url("example.com/a").unwrap(),
            "http://example.com/a"
        );
        assert_eq!(preview_url("about:blank").unwrap(), "about:blank");
    }

    #[test]
    fn fleet_preview_rejects_privileged_navigation() {
        for address in [
            "javascript:alert(1)",
            "file:///C:/Windows",
            "data:text/html,hello",
            "lineloft://open",
            "https://user:secret@example.com",
            "http://",
            "about:config",
            "",
        ] {
            assert!(preview_url(address).is_err(), "{address}");
        }
        assert!(!allowed_navigation("mailto:test@example.com"));
        assert!(allowed_navigation("http://localhost:5173"));
    }

    #[test]
    fn fleet_preview_starts_without_a_browser() {
        let mut surface = NativeSurface::default();
        surface.update_visibility(true);
        surface.release();
        surface.release();
        assert!(surface.webview.is_none());
        assert!(surface.context.is_none());
        assert!(!surface.visible);
    }

    #[test]
    fn wayland_selects_the_external_browser_action() {
        use raw_window_handle::{WaylandWindowHandle, XlibWindowHandle};
        use std::ptr::NonNull;
        let wayland = RawWindowHandle::Wayland(WaylandWindowHandle::new(NonNull::dangling()));
        assert!(
            embedding_problem(wayland)
                .unwrap()
                .contains("Open in Browser")
        );
        assert_eq!(
            embedding_problem(RawWindowHandle::Xlib(XlibWindowHandle::new(1))),
            None
        );
    }

    #[test]
    fn gtk_polling_backs_off_and_resumes_for_activity() {
        let mut interval = GtkPollInterval::default();
        for _ in 0..7 {
            assert_eq!(interval.next(true, false).as_millis(), 16);
        }
        assert_eq!(interval.next(true, false).as_millis(), 100);
        assert_eq!(interval.next(true, true).as_millis(), 16);
        assert_eq!(interval.next(false, false).as_millis(), 200);
        assert_eq!(interval.next(false, true).as_millis(), 200);
        assert_eq!(interval.next(true, false).as_millis(), 16);
    }
}
