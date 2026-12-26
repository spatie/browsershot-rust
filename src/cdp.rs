use crate::{ChromiumResult, Error};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
#[cfg(unix)]
use std::io::{Read, Write};
use std::{
    collections::{HashMap, HashSet},
    net::{TcpStream, ToSocketAddrs},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

enum Transport {
    Starting,
    WebSocket(Box<WebSocket<MaybeTlsStream<TcpStream>>>),
    #[cfg(windows)]
    WindowsPipe(crate::windows_pipe::Pipe),
    #[cfg(unix)]
    Pipe {
        reader: std::os::unix::net::UnixStream,
        writer: std::os::unix::net::UnixStream,
        buffer: Vec<u8>,
    },
}

pub(crate) struct Connection {
    transport: Transport,
    child: Option<Child>,
    _profile: Option<tempfile::TempDir>,
    session: Option<String>,
    context: Option<String>,
    next_id: u64,
    deadline: Instant,
    protocol_timeout: Duration,
    pub(crate) result: ChromiumResult,
    options: Value,
    pub(crate) loaded: bool,
    pub(crate) dom_loaded: bool,
    pub(crate) inflight: HashSet<String>,
    pub(crate) status: Option<u16>,
    main_frame: Option<String>,
    frames: HashSet<String>,
    pub(crate) downloads: HashSet<String>,
    requests: HashMap<String, String>,
    auth_attempts: HashSet<String>,
    initial_content: Option<(String, String)>,
    initial_file: Option<String>,
    render_url: Option<url::Url>,
    initial_request_sent: bool,
    post_requests: HashSet<String>,
    pub(crate) interacting: bool,
    collection_bytes: [usize; 5],
    document_responses: HashMap<u64, Value>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // Give Chrome time to flush persistent profiles before forcing termination.
            if self.send("Browser.close", json!({}), false).is_ok() {
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(2) {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Err(_) => break,
                        Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        } else if let Some(context) = self.context.take() {
            let _ = self.send(
                "Target.disposeBrowserContext",
                json!({"browserContextId":context}),
                false,
            );
        }
    }
}

impl Connection {
    pub(crate) fn open(shot: &crate::Browsershot) -> Result<Self, Error> {
        let deadline = Instant::now() + shot.duration("timeout");
        let remote = shot.options["remoteInstanceUrl"]
            .as_str()
            .map(|url| remote_endpoint(url, deadline))
            .or_else(|| {
                shot.options["browserWSEndpoint"]
                    .as_str()
                    .map(str::to_owned)
                    .map(Ok)
            });
        let mut connection = if let Some(endpoint) = remote {
            match endpoint.and_then(|endpoint| Self::websocket(&endpoint, deadline)) {
                Ok(transport) => Self::new(transport, None, None, shot, deadline),
                Err(Error::Timeout) => return Err(Error::Timeout),
                Err(error) if shot.options["throwOnRemoteConnectionError"] == true => {
                    return Err(Error::RemoteConnection(error.to_string()));
                }
                Err(_) => Self::launch(shot, deadline)?,
            }
        } else {
            Self::launch(shot, deadline)?
        };
        let mut target_options = json!({"url":"about:blank"});
        if connection.child.is_none() {
            let context = connection.call_browser(
                "Target.createBrowserContext",
                json!({"disposeOnDetach":true}),
            )?["browserContextId"]
                .as_str()
                .ok_or_else(|| Error::Protocol("missing browser context id".into()))?
                .to_owned();
            connection.context = Some(context.clone());
            target_options["browserContextId"] = json!(context);
        }
        let policy = shot.options["downloadBehavior"]["policy"]
            .as_str()
            .unwrap_or("deny");
        if !matches!(policy, "deny" | "allow" | "allowAndName" | "default") {
            return Err(Error::InvalidInput("unknown download policy".into()));
        }
        let mut downloads = json!({"behavior":policy,"eventsEnabled":policy != "deny"});
        if let Some(path) = shot.options["downloadBehavior"]["downloadPath"].as_str() {
            downloads["downloadPath"] = json!(path);
        }
        if let Some(context) = &connection.context {
            downloads["browserContextId"] = json!(context);
        }
        connection.call_browser("Browser.setDownloadBehavior", downloads)?;
        let target = connection.call_browser("Target.createTarget", target_options)?["targetId"]
            .as_str()
            .ok_or_else(|| Error::Protocol("missing target id".into()))?
            .to_owned();
        let session = connection.call_browser(
            "Target.attachToTarget",
            json!({"targetId":target,"flatten":true}),
        )?["sessionId"]
            .as_str()
            .ok_or_else(|| Error::Protocol("missing session id".into()))?
            .to_owned();
        connection.session = Some(session);
        Ok(connection)
    }

    fn new(
        transport: Transport,
        child: Option<Child>,
        profile: Option<tempfile::TempDir>,
        shot: &crate::Browsershot,
        deadline: Instant,
    ) -> Self {
        Self {
            transport,
            child,
            _profile: profile,
            session: None,
            context: None,
            next_id: 0,
            deadline,
            protocol_timeout: shot.duration("protocolTimeout"),
            result: ChromiumResult::default(),
            options: shot.options.clone(),
            loaded: false,
            dom_loaded: false,
            inflight: HashSet::new(),
            status: None,
            main_frame: None,
            frames: HashSet::new(),
            downloads: HashSet::new(),
            requests: HashMap::new(),
            auth_attempts: HashSet::new(),
            initial_content: None,
            initial_file: None,
            render_url: match &shot.source {
                crate::Source::Url(url) => url::Url::parse(url.trim()).ok(),
                _ => shot.options["contentUrl"]
                    .as_str()
                    .and_then(|url| url::Url::parse(url).ok()),
            },
            initial_request_sent: false,
            post_requests: HashSet::new(),
            interacting: false,
            collection_bytes: [2; 5],
            document_responses: HashMap::new(),
        }
    }

    fn launch(shot: &crate::Browsershot, deadline: Instant) -> Result<Self, Error> {
        let executable = shot.options["executablePath"]
            .as_str()
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("CHROME_PATH").map(Into::into))
            .or_else(find_chrome)
            .ok_or(Error::ChromeNotFound)?;
        let profile = if let Some(path) = &shot.temp_path {
            tempfile::tempdir_in(path)?
        } else {
            tempfile::tempdir()?
        };
        let profile_argument = shot.options["args"].as_array().and_then(|arguments| {
            arguments
                .iter()
                .rev()
                .find_map(|argument| argument.as_str()?.strip_prefix("--user-data-dir="))
        });
        let profile_path = profile_argument
            .or_else(|| shot.options["userDataDir"].as_str())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| profile.path().into());
        if !profile_path.is_absolute() {
            return Err(Error::InvalidInput(
                "user data directory must be absolute".into(),
            ));
        }
        let mut command = Command::new(executable);
        command
            .args([
                "--headless=new",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-dev-shm-usage",
                "--hide-scrollbars",
                "--allow-file-access-from-files",
                "--block-new-web-contents",
            ])
            .arg(format!("--user-data-dir={}", profile_path.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(arguments) = shot.options["args"].as_array() {
            for argument in arguments {
                command.arg(argument.as_str().ok_or_else(|| {
                    Error::InvalidInput("Chromium arguments must be strings".into())
                })?);
            }
        }
        if let Some(environment) = shot.options["env"].as_object() {
            for (key, value) in environment {
                command.env(
                    key,
                    value.as_str().ok_or_else(|| {
                        Error::InvalidInput("environment values must be strings".into())
                    })?,
                );
            }
        }
        if shot.options["noSandbox"] == true {
            command.arg("--no-sandbox");
        }
        if let Some(proxy) = shot.options["proxyServer"].as_str() {
            command.arg(format!("--proxy-server={proxy}"));
        }
        if shot.options["pipe"] == true {
            #[cfg(unix)]
            {
                use command_fds::{CommandFdExt, FdMapping};
                use std::os::{fd::OwnedFd, unix::net::UnixStream};
                let (writer, child_read) = UnixStream::pair()?;
                let (reader, child_write) = UnixStream::pair()?;
                reader.set_nonblocking(true)?;
                writer.set_write_timeout(Some(Duration::from_secs(1)))?;
                command.arg("--remote-debugging-pipe");
                command
                    .fd_mappings(vec![
                        FdMapping {
                            parent_fd: OwnedFd::from(child_read),
                            child_fd: 3,
                        },
                        FdMapping {
                            parent_fd: OwnedFd::from(child_write),
                            child_fd: 4,
                        },
                    ])
                    .map_err(|error| Error::Protocol(error.to_string()))?;
                let child = command.spawn()?;
                return Ok(Self::new(
                    Transport::Pipe {
                        reader,
                        writer,
                        buffer: Vec::new(),
                    },
                    Some(child),
                    Some(profile),
                    shot,
                    deadline,
                ));
            }
            #[cfg(windows)]
            {
                let (child, pipe) = crate::windows_pipe::Pipe::launch(&mut command)?;
                return Ok(Self::new(
                    Transport::WindowsPipe(pipe),
                    Some(child),
                    Some(profile),
                    shot,
                    deadline,
                ));
            }
            #[cfg(not(any(unix, windows)))]
            return Err(Error::InvalidInput(
                "DevTools pipes are not supported on this platform".into(),
            ));
        }
        command.arg("--remote-debugging-port=0");
        let endpoint_file = profile_path.join("DevToolsActivePort");
        let previous_endpoint = std::fs::read_to_string(&endpoint_file).ok();
        let child = command.spawn()?;
        // Install the child guard before any fallible startup work.
        let mut guard = Self::new(
            Transport::Starting,
            Some(child),
            Some(profile),
            shot,
            deadline,
        );
        loop {
            guard.check_deadline()?;
            if let Some(status) = guard
                .child
                .as_mut()
                .map(Child::try_wait)
                .transpose()?
                .flatten()
            {
                return Err(Error::ChromeExited(status.to_string()));
            }
            if let Ok(contents) = std::fs::read_to_string(&endpoint_file)
                && Some(&contents) != previous_endpoint.as_ref()
            {
                let mut lines = contents.lines();
                if let (Some(port), Some(path)) = (lines.next(), lines.next()) {
                    guard.transport =
                        Self::websocket(&format!("ws://127.0.0.1:{port}{path}"), deadline)?;
                    return Ok(guard);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn websocket(endpoint: &str, deadline: Instant) -> Result<Transport, Error> {
        let url = url::Url::parse(endpoint)
            .map_err(|error| Error::RemoteConnection(error.to_string()))?;
        if !matches!(url.scheme(), "ws" | "wss") {
            return Err(Error::InvalidInput(
                "WebSocket endpoint must use ws or wss".into(),
            ));
        }
        let host = url
            .host_str()
            .ok_or_else(|| Error::InvalidInput("missing WebSocket hostname".into()))?;
        let port = url
            .port_or_known_default()
            .ok_or_else(|| Error::InvalidInput("missing WebSocket port".into()))?;
        let mut last_error = None;
        for address in (host, port).to_socket_addrs()? {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(Error::Timeout)?;
            match TcpStream::connect_timeout(&address, remaining.min(Duration::from_secs(5))) {
                Ok(stream) => {
                    stream.set_nodelay(true)?;
                    stream.set_read_timeout(Some(remaining))?;
                    stream.set_write_timeout(Some(remaining))?;
                    let (mut socket, _) =
                        tungstenite::client_tls(endpoint, stream).map_err(|error| {
                            if Instant::now() >= deadline {
                                Error::Timeout
                            } else {
                                Error::RemoteConnection(error.to_string())
                            }
                        })?;
                    match socket.get_mut() {
                        MaybeTlsStream::Plain(stream) => {
                            stream.set_nonblocking(true)?;
                        }
                        MaybeTlsStream::Rustls(stream) => {
                            stream.sock.set_nonblocking(true)?;
                        }
                        _ => return Err(Error::Protocol("unsupported TLS transport".into())),
                    }
                    return Ok(Transport::WebSocket(Box::new(socket)));
                }
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error
            .map(Error::Io)
            .unwrap_or_else(|| Error::RemoteConnection("hostname has no addresses".into())))
    }

    pub(crate) fn check_deadline(&self) -> Result<(), Error> {
        if Instant::now() >= self.deadline {
            Err(Error::Timeout)
        } else {
            Ok(())
        }
    }

    fn send(&mut self, method: &str, params: Value, session: bool) -> Result<u64, Error> {
        self.next_id += 1;
        let mut message = json!({"id":self.next_id,"method":method,"params":params});
        if session {
            message["sessionId"] = json!(self.session);
        }
        let text = message.to_string();
        match &mut self.transport {
            Transport::Starting => return Err(Error::Protocol("Chrome is still starting".into())),
            Transport::WebSocket(socket) => {
                let deadline = (Instant::now() + self.protocol_timeout).min(self.deadline);
                let mut pending = socket.send(Message::Text(text.into()));
                // Tungstenite retains partially written frames; flushing must not resend them.
                while matches!(&pending, Err(tungstenite::Error::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock)
                {
                    if Instant::now() >= deadline {
                        return Err(Error::Timeout);
                    }
                    std::thread::sleep(Duration::from_millis(1));
                    pending = socket.flush();
                }
                pending?;
            }
            #[cfg(windows)]
            Transport::WindowsPipe(pipe) => pipe.send(&text)?,
            #[cfg(unix)]
            Transport::Pipe { writer, .. } => {
                writer.write_all(text.as_bytes())?;
                writer.write_all(&[0])?;
            }
        }
        Ok(self.next_id)
    }

    fn receive(&mut self) -> Result<Option<Value>, Error> {
        self.check_deadline()?;
        let message = match &mut self.transport {
            Transport::Starting => Err(Error::Protocol("Chrome is still starting".into())),
            #[cfg(windows)]
            Transport::WindowsPipe(pipe) => pipe
                .receive()?
                .map(|bytes| serde_json::from_slice(&bytes).map_err(Error::from))
                .transpose(),
            Transport::WebSocket(socket) => match socket.read() {
                Ok(Message::Text(text)) => Ok(Some(serde_json::from_str(&text)?)),
                Ok(Message::Close(_)) => {
                    Err(Error::Protocol("Chrome closed the connection".into()))
                }
                Ok(_) => Ok(None),
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    Ok(None)
                }
                Err(error) => Err(error.into()),
            },
            #[cfg(unix)]
            Transport::Pipe { reader, buffer, .. } => {
                if let Some(end) = buffer.iter().position(|byte| *byte == 0) {
                    let message = serde_json::from_slice(&buffer[..end])?;
                    buffer.drain(..=end);
                    return Ok(Some(message));
                }
                let mut chunk = [0; 65536];
                match reader.read(&mut chunk) {
                    Ok(0) => Err(Error::Protocol("Chrome closed the pipe".into())),
                    Ok(count) => {
                        buffer.extend_from_slice(&chunk[..count]);
                        Ok(None)
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        Ok(None)
                    }
                    Err(error) => Err(error.into()),
                }
            }
        }?;
        if message.is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(message)
    }

    fn call_browser(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.call_inner(method, params, false)
    }
    pub(crate) fn call(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.call_inner(method, params, true)
    }
    fn call_inner(&mut self, method: &str, params: Value, session: bool) -> Result<Value, Error> {
        let deadline = (Instant::now() + self.protocol_timeout).min(self.deadline);
        let id = self.send(method, params, session)?;
        loop {
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            if let Some(message) = self.receive()? {
                if message["id"] == id {
                    if !message["error"].is_null() {
                        return Err(Error::Protocol(format!("{method}: {}", message["error"])));
                    }
                    return Ok(message["result"].clone());
                }
                self.event(&message)?;
            }
        }
    }

    pub(crate) fn pump(&mut self) -> Result<(), Error> {
        if let Some(message) = self.receive()? {
            self.event(&message)?;
        }
        Ok(())
    }

    pub(crate) fn sleep(&mut self, duration: Duration) -> Result<(), Error> {
        let end = Instant::now() + duration;
        while Instant::now() < end {
            self.pump()?;
        }
        Ok(())
    }

    pub(crate) fn content(&mut self, url: String, html: String) {
        self.initial_content = Some((url, html));
    }
    pub(crate) fn initial_file(&mut self, url: String) {
        self.initial_file = Some(url);
    }
    pub(crate) fn block_local_files(&mut self) {
        self.options["blockLocalFileAccess"] = json!(true);
    }

    pub(crate) fn main_frame(&mut self, frame: String) {
        self.frames.insert(frame.clone());
        self.main_frame = Some(frame);
    }

    fn same_site(&self, value: &str) -> bool {
        let Some(target) = &self.render_url else {
            return false;
        };
        let Ok(other) = url::Url::parse(value) else {
            return false;
        };
        matches!(target.scheme(), "http" | "https")
            && matches!(other.scheme(), "http" | "https")
            && (target.origin() == other.origin()
                || (target.scheme() == "http"
                    && other.scheme() == "https"
                    && target.host() == other.host()
                    && target.port().is_none()
                    && other.port().is_none()))
    }

    fn response(&mut self, response: &Value, main: bool) {
        let record = json!({"url":response["url"],"status":response["status"],"reason":response["statusText"],"headers":response["headers"]});
        if main {
            self.status = response["status"].as_f64().map(|value| value as u16);
            collect(
                &mut self.result.redirect_history,
                &mut self.collection_bytes[0],
                record,
                10_000,
            );
        }
        if response["status"]
            .as_f64()
            .is_some_and(|status| !(200.0..400.0).contains(&status))
        {
            collect(
                &mut self.result.failed_requests,
                &mut self.collection_bytes[1],
                json!({"status":response["status"],"url":response["url"]}),
                10_000,
            );
        }
    }

    fn event(&mut self, event: &Value) -> Result<(), Error> {
        let params = &event["params"];
        match event["method"].as_str() {
            Some("Browser.downloadWillBegin")
                if params["frameId"]
                    .as_str()
                    .is_some_and(|frame| self.frames.contains(frame)) =>
            {
                if let Some(guid) = params["guid"].as_str() {
                    self.downloads.insert(guid.to_owned());
                }
                return Ok(());
            }
            Some("Browser.downloadProgress") if params["state"] != "inProgress" => {
                if let Some(guid) = params["guid"].as_str() {
                    self.downloads.remove(guid);
                }
                return Ok(());
            }
            _ => {}
        }
        if let Some(params) = event["id"]
            .as_u64()
            .and_then(|id| self.document_responses.remove(&id))
        {
            if !event["error"].is_null() {
                return Err(Error::Protocol(format!(
                    "reading document response: {}",
                    event["error"]
                )));
            }
            let mut headers = params["responseHeaders"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            headers.retain(|header| {
                !matches!(
                    header["name"]
                        .as_str()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "content-encoding" | "content-length" | "transfer-encoding"
                )
            });
            headers.push(json!({"name":"Content-Security-Policy","value":SANDBOX_WITHOUT_POPUPS}));
            let body = event["result"]["body"].as_str().unwrap_or("");
            let body = if event["result"]["base64Encoded"] == true {
                body.to_owned()
            } else {
                STANDARD.encode(body)
            };
            self.send("Fetch.fulfillRequest", json!({"requestId":params["requestId"],"responseCode":params["responseStatusCode"],"responseHeaders":headers,"body":body}), true)?;
            return Ok(());
        }
        if event["sessionId"].as_str() != self.session.as_deref() {
            return Ok(());
        }
        let params = &event["params"];
        match event["method"].as_str().unwrap_or("") {
            "Page.frameAttached" => {
                if let Some(frame) = params["frameId"].as_str() {
                    self.frames.insert(frame.to_owned());
                }
            }
            "Page.frameDetached" => {
                if let Some(frame) = params["frameId"].as_str() {
                    self.frames.remove(frame);
                }
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                if let Some(frame) = params["frame"]["id"].as_str() {
                    self.main_frame(frame.to_owned());
                }
            }
            "Page.frameRequestedNavigation"
                if params["frameId"].as_str() == self.main_frame.as_deref()
                    && params["disposition"] == "currentTab" =>
            {
                self.loaded = false;
                self.dom_loaded = false;
            }
            "Page.navigatedWithinDocument"
                if params["frameId"].as_str() == self.main_frame.as_deref() =>
            {
                self.loaded = true;
                self.dom_loaded = true;
            }
            "Page.frameStartedLoading"
                if params["frameId"].as_str() == self.main_frame.as_deref() =>
            {
                self.loaded = false;
                self.dom_loaded = false;
            }
            "Page.frameStoppedLoading"
                if params["frameId"].as_str() == self.main_frame.as_deref() =>
            {
                self.loaded = true;
                self.dom_loaded = true;
            }
            "Page.loadEventFired" => self.loaded = true,
            "Page.domContentEventFired" => self.dom_loaded = true,
            "Page.javascriptDialogOpening" if self.options["dismissDialogs"] == true => {
                self.send("Page.handleJavaScriptDialog", json!({"accept":false}), true)?;
            }
            "Network.requestWillBeSent" => {
                let id = params["requestId"].as_str().unwrap_or("").to_owned();
                let url = params["request"]["url"].as_str().unwrap_or("").to_owned();
                self.inflight.insert(id.clone());
                self.requests.insert(id, url.clone());
                if self.options["disableCaptureURLS"] != true {
                    collect(
                        &mut self.result.requests,
                        &mut self.collection_bytes[2],
                        json!({"url":url}),
                        10_000,
                    );
                }
                if !params["redirectResponse"].is_null() {
                    self.response(
                        &params["redirectResponse"],
                        params["type"] == "Document"
                            && params["frameId"].as_str() == self.main_frame.as_deref(),
                    );
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                let id = params["requestId"].as_str().unwrap_or("");
                self.inflight.remove(id);
                let url = self.requests.remove(id);
                if event["method"] == "Network.loadingFailed" {
                    collect(
                        &mut self.result.failed_requests,
                        &mut self.collection_bytes[1],
                        json!({"url":url,"error":params["errorText"]}),
                        10_000,
                    );
                }
            }
            "Network.responseReceived" => self.response(
                &params["response"],
                params["type"] == "Document"
                    && params["frameId"].as_str() == self.main_frame.as_deref(),
            ),
            "Runtime.consoleAPICalled" => {
                let text = params["args"]
                    .as_array()
                    .map(|args| {
                        args.iter()
                            .map(|arg| {
                                if !arg["objectId"].is_null() {
                                    format!(
                                        "JSHandle@{}",
                                        arg["subtype"]
                                            .as_str()
                                            .or(arg["type"].as_str())
                                            .unwrap_or("object")
                                    )
                                } else if let Some(value) = arg.get("value") {
                                    value
                                        .as_str()
                                        .map_or_else(|| value.to_string(), str::to_owned)
                                } else {
                                    arg["unserializableValue"]
                                        .as_str()
                                        .unwrap_or("undefined")
                                        .trim_end_matches('n')
                                        .to_owned()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let frames = params["stackTrace"]["callFrames"].as_array().map(|frames| frames.iter().map(|frame| json!({"url":frame["url"],"lineNumber":frame["lineNumber"],"columnNumber":frame["columnNumber"]})).collect::<Vec<_>>()).unwrap_or_default();
                let location = frames.first().cloned().unwrap_or_else(|| json!({}));
                let kind = if params["type"] == "warning" {
                    "warn"
                } else {
                    params["type"].as_str().unwrap_or("log")
                };
                collect(
                    &mut self.result.console_messages,
                    &mut self.collection_bytes[3],
                    json!({"type":kind,"message":text,"location":location,"stackTrace":frames}),
                    100_000,
                );
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let exception = &details["exception"];
                let name = exception["className"].as_str().unwrap_or("Error");
                let message = if let Some(value) = exception.get("value") {
                    value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_owned)
                } else {
                    let description = exception["description"]
                        .as_str()
                        .or(details["text"].as_str())
                        .unwrap_or("unknown error");
                    description
                        .strip_prefix(&format!("{name}: "))
                        .unwrap_or(description)
                        .split("\n    at ")
                        .next()
                        .unwrap_or(description)
                        .to_owned()
                };
                collect(
                    &mut self.result.page_errors,
                    &mut self.collection_bytes[4],
                    json!({"name":name,"message":message}),
                    10_000,
                );
            }
            "Fetch.authRequired" => {
                let id = params["requestId"].as_str().unwrap_or("").to_owned();
                let allowed = params["authChallenge"]["source"] == "Proxy"
                    || params["authChallenge"]["origin"]
                        .as_str()
                        .is_some_and(|origin| self.same_site(origin));
                let first = self.auth_attempts.insert(id.clone());
                let response = if allowed && first {
                    json!({"response":"ProvideCredentials","username":self.options["authentication"]["username"],"password":self.options["authentication"]["password"]})
                } else {
                    json!({"response":"CancelAuth"})
                };
                self.send(
                    "Fetch.continueWithAuth",
                    json!({"requestId":id,"authChallengeResponse":response}),
                    true,
                )?;
            }
            "Fetch.requestPaused" => self.intercept(params)?,
            _ => {}
        }
        Ok(())
    }

    fn intercept(&mut self, params: &Value) -> Result<(), Error> {
        if !params["responseStatusCode"].is_null() {
            if params["responseStatusCode"].as_u64().is_some_and(|status| {
                (300..400).contains(&status) || status == 204 || status == 205
            }) {
                self.send(
                    "Fetch.continueRequest",
                    json!({"requestId":params["requestId"]}),
                    true,
                )?;
            } else {
                let id = self.send(
                    "Fetch.getResponseBody",
                    json!({"requestId":params["requestId"]}),
                    true,
                )?;
                self.document_responses.insert(id, params.clone());
            }
            return Ok(());
        }
        if !params["responseErrorReason"].is_null() {
            self.send(
                "Fetch.continueRequest",
                json!({"requestId":params["requestId"]}),
                true,
            )?;
            return Ok(());
        }
        let request = &params["request"];
        let url = request["url"].as_str().unwrap_or("");
        let document = params["resourceType"] == "Document";
        let main = document && params["frameId"].as_str() == self.main_frame.as_deref();
        let first = main && !self.initial_request_sent;
        if first {
            self.initial_request_sent = true;
        }
        let repeated_post = params["redirectedRequestId"]
            .as_str()
            .is_some_and(|id| self.post_requests.contains(id))
            && request["method"] == "POST";
        let local = url.starts_with("file:");
        let initial = self.initial_file.as_deref() == Some(url)
            && document
            && params["frameId"].as_str() == self.main_frame.as_deref();
        if initial {
            self.initial_file = None;
        }
        let blocked = (local
            && self.options["blockLocalFileAccess"] == true
            && self.options["allowLocalFileAccess"] != true
            && !initial)
            || (self.options["disableImages"] == true && params["resourceType"] == "Image")
            || self.options["blockUrls"].as_array().is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.as_str().is_some_and(|part| url.contains(part)))
            })
            || self.options["blockDomains"]
                .as_array()
                .is_some_and(|items| {
                    url::Url::parse(url).ok().is_some_and(|url| {
                        items.iter().filter_map(Value::as_str).any(|item| {
                            let host = normalize_hostname(item);
                            !host.is_empty()
                                && host == normalize_hostname(url.host_str().unwrap_or(""))
                        })
                    })
                })
            || (self.options["disableRedirects"] == true
                && document
                && (!params["redirectedRequestId"].is_null()
                    || (main && !first && !self.interacting)))
            || (repeated_post && !self.same_site(url));
        if blocked {
            self.send(
                "Fetch.failRequest",
                json!({"requestId":params["requestId"],"errorReason":if main && !first && params["redirectedRequestId"].is_null() {"Aborted"} else {"BlockedByClient"}}),
                true,
            )?;
            return Ok(());
        }
        let mut headers = request["headers"].as_object().cloned().unwrap_or_default();
        if document
            && self.same_site(url)
            && let Some(extra) = self.options["extraNavigationHTTPHeaders"].as_object()
        {
            headers.extend(extra.clone());
        }
        if let Some((content_url, html)) = &self.initial_content
            && url.trim_end_matches('/') == content_url.trim_end_matches('/')
            && first
        {
            self.send("Fetch.fulfillRequest",json!({"requestId":params["requestId"],"responseCode":200,"responseHeaders":[{"name":"Content-Type","value":"text/html; charset=utf-8"},{"name":"Content-Security-Policy","value":SANDBOX_WITHOUT_POPUPS}],"body":STANDARD.encode(html)}),true)?;
            return Ok(());
        }
        if initial {
            let path = url::Url::parse(url)
                .ok()
                .and_then(|url| url.to_file_path().ok())
                .ok_or_else(|| Error::InvalidInput("invalid temporary HTML URL".into()))?;
            let html = std::fs::read(path)?;
            self.send("Fetch.fulfillRequest",json!({"requestId":params["requestId"],"responseCode":200,"responseHeaders":[{"name":"Content-Type","value":"text/html; charset=utf-8"},{"name":"Content-Security-Policy","value":SANDBOX_WITHOUT_POPUPS}],"body":STANDARD.encode(html)}),true)?;
            return Ok(());
        }
        let mut continuation = json!({"requestId":params["requestId"]});
        if (first || repeated_post)
            && self.same_site(url)
            && let Some(fields) = self.options["postParams"].as_object()
        {
            if let Some(id) = params["requestId"].as_str() {
                self.post_requests.insert(id.to_owned());
            }
            headers = request["headers"].as_object().cloned().unwrap_or_default();
            let data = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(
                    fields
                        .iter()
                        .map(|(key, value)| (key, value.as_str().unwrap_or(""))),
                )
                .finish();
            continuation["method"] = json!("POST");
            continuation["postData"] = json!(STANDARD.encode(data));
            headers.insert(
                "Content-Type".into(),
                json!("application/x-www-form-urlencoded"),
            );
        }
        continuation["headers"] = json!(
            headers
                .into_iter()
                .map(|(name, value)| json!({"name":name,"value":value}))
                .collect::<Vec<_>>()
        );
        self.send("Fetch.continueRequest", continuation, true)?;
        Ok(())
    }
}

const SANDBOX_WITHOUT_POPUPS: &str = "sandbox allow-downloads allow-forms allow-modals allow-orientation-lock allow-pointer-lock allow-presentation allow-same-origin allow-scripts allow-top-navigation";

pub(crate) fn normalize_hostname(host: &str) -> String {
    host.trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn collect(list: &mut Vec<Value>, bytes: &mut usize, mut entry: Value, max_string: usize) {
    if list.len() >= 10_000 || *bytes >= 2 * 1024 * 1024 {
        return;
    }
    fn truncate(value: &mut Value, limit: usize) {
        match value {
            Value::String(text) if text.len() > limit => {
                if let Some((end, _)) = text.char_indices().nth(limit) {
                    text.truncate(end);
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| truncate(item, limit)),
            Value::Object(items) => items.values_mut().for_each(|item| truncate(item, limit)),
            _ => {}
        }
    }
    truncate(&mut entry, max_string);
    let size = entry.to_string().len() + usize::from(!list.is_empty());
    if *bytes + size <= 2 * 1024 * 1024 {
        *bytes += size;
        list.push(entry);
    }
}

fn remote_endpoint(url: &str, deadline: Instant) -> Result<String, Error> {
    let timeout = deadline
        .checked_duration_since(Instant::now())
        .ok_or(Error::Timeout)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout.min(Duration::from_secs(5))))
        .build()
        .into();
    let response: Value = agent
        .get(format!("{}/json/version", url.trim_end_matches('/')))
        .call()
        .map_err(|error| Error::RemoteConnection(error.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|error| Error::RemoteConnection(error.to_string()))?;
    response["webSocketDebuggerUrl"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::RemoteConnection("missing webSocketDebuggerUrl".into()))
}

fn find_chrome() -> Option<std::path::PathBuf> {
    let names = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome.exe",
    ];
    if let Some(paths) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&paths) {
            for name in names {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    for path in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
    ] {
        if std::path::Path::new(path).is_file() {
            return Some(path.into());
        }
    }
    None
}
