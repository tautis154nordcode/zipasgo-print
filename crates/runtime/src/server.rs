use crate::{
    config::AgentConfig,
    ip_whitelist::is_client_ip_allowed,
    logs::TaskLogEntry,
    printing::PrintError,
    protocol::{
        is_allowed_origin, ClientMessage, ErrorCode, JobStatus, JobValidationError,
        PrintQueueJobInfo, PrinterDetails, ServerMessage,
    },
    queue::QueueError,
    state::AgentState,
};
use axum::{
    extract::{
        connect_info::ConnectInfo,
        ws::{Message, WebSocket, WebSocketUpgrade},
        Request, State,
    },
    http::{header::ORIGIN, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::HashSet,
    net::{AddrParseError, IpAddr, SocketAddr},
    str::FromStr,
};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
const BIND_HOST: &str = "127.0.0.1";

/// Errors that can occur while binding or starting the local service.
#[derive(Debug, Error)]
pub enum ServerError {
    #[error("server bind failed: {0}")]
    Bind(#[from] std::io::Error),
    #[error("invalid server address: {0}")]
    InvalidAddress(#[from] AddrParseError),
}

/// Builds the routes that expose only the PrintBridge WebSocket protocol.
pub fn router(state: AgentState) -> Router {
    Router::new()
        .route("/ws", get(ws_handler))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            ip_whitelist_middleware,
        ))
        .with_state(state)
}

/// Parses the service bind address. Only the websites open on this computer may reach the agent.
pub fn configured_addr(config: &AgentConfig) -> Result<SocketAddr, AddrParseError> {
    SocketAddr::from_str(&format!("{}:{}", BIND_HOST, config.service.port))
}

/// Runs the local service in the current task.
pub async fn bind_listener(config: &AgentConfig) -> Result<(SocketAddr, TcpListener), ServerError> {
    let addr = configured_addr(config)?;
    let listener = TcpListener::bind(addr).await?;
    let addr = listener.local_addr()?;
    Ok((addr, listener))
}

/// Runs the local service with an already bound listener.
pub async fn serve_listener(state: AgentState, listener: TcpListener) -> Result<(), ServerError> {
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

/// Runs the service with an already bound listener and stops gracefully on cancellation.
pub async fn serve_listener_until(
    state: AgentState,
    listener: TcpListener,
    shutdown: CancellationToken,
) -> Result<(), ServerError> {
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown.cancelled_owned())
    .await?;
    Ok(())
}

/// Runs the local service in the current task.
pub async fn run_server(state: AgentState) -> Result<(), ServerError> {
    let config = state.config.read().await.clone();
    let (_, listener) = bind_listener(&config).await?;
    serve_listener(state, listener).await
}

/// Upgrades an allowed browser connection to the PrintBridge WebSocket protocol.
async fn ws_handler(
    State(state): State<AgentState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = headers
        .get(ORIGIN)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if !is_ws_origin_allowed(&state, origin.as_deref()).await {
        return StatusCode::FORBIDDEN.into_response();
    }

    ws.on_upgrade(move |socket| handle_socket(state, socket))
}

/// Checks whether the WebSocket request origin is allowed by the current configuration.
pub async fn is_ws_origin_allowed(state: &AgentState, origin: Option<&str>) -> bool {
    let config = state.config.read().await;
    is_allowed_origin(origin, &config.security.allowed_origins)
}

/// Checks whether the client IP is allowed by the current configuration.
pub async fn is_client_ip_allowed_for_state(state: &AgentState, client_ip: IpAddr) -> bool {
    let config = state.config.read().await;
    is_client_ip_allowed(client_ip, &config.security.allowed_ips)
}

/// Blocks clients outside the IP allow list before every HTTP/WebSocket route.
async fn ip_whitelist_middleware(
    State(state): State<AgentState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(ConnectInfo(addr)) = request.extensions().get::<ConnectInfo<SocketAddr>>() else {
        return next.run(request).await;
    };

    if is_client_ip_allowed_for_state(&state, addr.ip()).await {
        next.run(request).await
    } else {
        client_ip_error_response()
    }
}

/// Builds the HTTP error response for a client IP outside the allow list.
fn client_ip_error_response() -> Response {
    StatusCode::FORBIDDEN.into_response()
}

/// Handles one WebSocket connection, forwarding only the tasks this connection submitted.
async fn handle_socket(state: AgentState, socket: WebSocket) {
    let (mut sender, mut receiver) = socket.split();
    let mut status_events = state.subscribe_status_events();
    // Each browser connection only receives status events of the tasks it submitted.
    let mut accepted_job_ids = HashSet::new();

    loop {
        tokio::select! {
            result = receiver.next() => {
                let Some(result) = result else {
                    break;
                };
                let message = match result {
                    Ok(message) => message,
                    Err(error) => {
                        log::debug!("websocket receive failed: {error}");
                        break;
                    }
                };

                let outcome = match message {
                    Message::Text(text) => handle_client_text(&state, &text).await,
                    Message::Ping(payload) => {
                        if sender.send(Message::Pong(payload)).await.is_err() {
                            break;
                        }
                        continue;
                    }
                    Message::Close(_) => break,
                    _ => continue,
                };

                accepted_job_ids.extend(outcome.accepted_job_ids);
                match serde_json::to_string(&outcome.response) {
                    Ok(json) => {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        log::error!(
                            "websocket response serialization failed: {error}"
                        );
                        break;
                    }
                }
            }
            event = status_events.recv() => {
                match event {
                    Ok(entry) => {
                        let Some(response) =
                            status_message_for_connection(&entry, &accepted_job_ids)
                        else {
                            continue;
                        };
                        match serde_json::to_string(&response) {
                            Ok(json) => {
                                if sender.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                            Err(error) => {
                                log::error!(
                                    "websocket status serialization failed: {error}"
                                );
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        log::debug!(
                            "websocket status receiver skipped {skipped} events"
                        );
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

/// Result of handling one client message, including the tasks newly bound to this socket.
struct ClientTextOutcome {
    response: ServerMessage,
    accepted_job_ids: Vec<String>,
}

impl ClientTextOutcome {
    /// Builds a response that accepted no new task.
    fn response(response: ServerMessage) -> Self {
        Self {
            response,
            accepted_job_ids: Vec::new(),
        }
    }
}

/// Parses one client text frame and returns the protocol response.
async fn handle_client_text(state: &AgentState, text: &str) -> ClientTextOutcome {
    let message = match serde_json::from_str::<ClientMessage>(text) {
        Ok(message) => message,
        Err(error) => {
            return ClientTextOutcome::response(ServerMessage::Error {
                request_id: None,
                error_code: ErrorCode::InvalidMessage,
                message: error.to_string(),
            });
        }
    };

    match message {
        ClientMessage::Ping { time } => ClientTextOutcome::response(ServerMessage::Pong {
            time,
            agent_status: "ready".to_string(),
        }),
        ClientMessage::GetPrintersList { request_id } => match state.printing.list_printers() {
            Ok(mut printers) => {
                if let Some(default_printer) =
                    state.config.read().await.printing.default_printer.clone()
                {
                    for printer in &mut printers {
                        printer.is_default = printer.name == default_printer;
                    }
                }

                ClientTextOutcome::response(ServerMessage::PrintersList {
                    request_id,
                    printers,
                })
            }
            Err(error) => {
                ClientTextOutcome::response(print_error_response(Some(request_id), error))
            }
        },
        ClientMessage::GetPrinterInfo {
            request_id,
            printer_name,
        } => {
            let printer = match state.printing.list_printers() {
                Ok(printers) => printers
                    .into_iter()
                    .find(|printer| printer.name == printer_name),
                Err(error) => {
                    return ClientTextOutcome::response(print_error_response(
                        Some(request_id),
                        error,
                    ));
                }
            };

            let Some(printer) = printer else {
                return ClientTextOutcome::response(print_error_response(
                    Some(request_id),
                    PrintError::PrinterNotFound(printer_name),
                ));
            };

            let papers = match state.printing.list_papers(&printer.name) {
                Ok(papers) => papers,
                Err(error) => {
                    return ClientTextOutcome::response(print_error_response(
                        Some(request_id),
                        error,
                    ));
                }
            };
            // Only preselects the paper on the website, so a printer that cannot tell is not an error.
            let current_paper = state.printing.current_paper(&printer.name).ok().flatten();
            let trays = match state.printing.list_trays(&printer.name) {
                Ok(trays) => trays,
                Err(error) => {
                    return ClientTextOutcome::response(print_error_response(
                        Some(request_id),
                        error,
                    ));
                }
            };
            let media_types = match state.printing.list_media_types(&printer.name) {
                Ok(media_types) => media_types,
                Err(error) => {
                    return ClientTextOutcome::response(print_error_response(
                        Some(request_id),
                        error,
                    ));
                }
            };

            ClientTextOutcome::response(ServerMessage::PrinterInfo {
                request_id,
                printer: PrinterDetails {
                    name: printer.name,
                    is_default: printer.is_default,
                    dpi: printer.dpi,
                    port: printer.port,
                    is_local: printer.is_local,
                    is_network: printer.is_network,
                    is_virtual: printer.is_virtual,
                    papers,
                    current_paper,
                    trays,
                    media_types,
                },
            })
        }
        ClientMessage::GetPrintQueue { request_id } => {
            let jobs = state
                .queue
                .lock()
                .await
                .pending_jobs()
                .into_iter()
                .map(|queued| PrintQueueJobInfo {
                    request_id: queued.request_id,
                    batch_id: queued.batch_id,
                    job_id: queued.job.job_id,
                    status: JobStatus::Queued,
                    message: Some("queued".to_string()),
                })
                .collect();

            ClientTextOutcome::response(ServerMessage::PrintQueue { request_id, jobs })
        }
        ClientMessage::Print { request_id, job } => {
            let max_file_size_mb = state.config.read().await.limits.max_file_size_mb;
            if let Err(error) = job.validate_for_acceptance(max_file_size_mb) {
                return ClientTextOutcome::response(job_validation_error_response(
                    Some(request_id),
                    error,
                ));
            }
            let job_id = job.job_id.clone();
            let result = state.queue.lock().await.accept_job(request_id.clone(), job);
            match result {
                Ok(()) => {
                    state.queue_notify.notify_one();
                    ClientTextOutcome {
                        accepted_job_ids: vec![job_id.clone()],
                        response: ServerMessage::JobStatus {
                            request_id: Some(request_id),
                            job_id,
                            status: JobStatus::Queued,
                            message: Some("queued".to_string()),
                        },
                    }
                }
                Err(error) => {
                    ClientTextOutcome::response(queue_error_response(Some(request_id), error))
                }
            }
        }
        ClientMessage::PrintBatch {
            request_id,
            batch_id,
            jobs,
        } => {
            let max_batch_jobs = state.config.read().await.limits.max_batch_jobs;
            if jobs.len() > max_batch_jobs {
                return ClientTextOutcome::response(ServerMessage::Error {
                    request_id: Some(request_id),
                    error_code: ErrorCode::BatchTooLarge,
                    message: "batch contains too many jobs".to_string(),
                });
            }
            let max_file_size_mb = state.config.read().await.limits.max_file_size_mb;
            for job in &jobs {
                if let Err(error) = job.validate_for_acceptance(max_file_size_mb) {
                    return ClientTextOutcome::response(job_validation_error_response(
                        Some(request_id),
                        error,
                    ));
                }
            }
            // Keeps every accepted task ID, so later worker status broadcasts
            // are filtered down to this WebSocket connection only.
            let queued = jobs.len();
            let job_ids = jobs
                .iter()
                .map(|job| job.job_id.clone())
                .collect::<Vec<_>>();
            let response_job_id = batch_id.clone();
            let result = state
                .queue
                .lock()
                .await
                .accept_batch(request_id.clone(), batch_id, jobs);
            match result {
                Ok(()) => {
                    state.queue_notify.notify_one();
                    ClientTextOutcome {
                        accepted_job_ids: job_ids,
                        response: ServerMessage::JobStatus {
                            request_id: Some(request_id),
                            job_id: response_job_id,
                            status: JobStatus::Queued,
                            message: Some(format!("batch accepted: {queued} jobs queued")),
                        },
                    }
                }
                Err(error) => {
                    ClientTextOutcome::response(queue_error_response(Some(request_id), error))
                }
            }
        }
    }
}

/// Converts a task log entry into a WebSocket status message for one connection.
fn status_message_for_connection(
    entry: &TaskLogEntry,
    accepted_job_ids: &HashSet<String>,
) -> Option<ServerMessage> {
    let job_id = entry.job_id.as_ref()?;
    if !accepted_job_ids.contains(job_id) {
        return None;
    }

    Some(ServerMessage::JobStatus {
        request_id: entry.request_id.clone(),
        job_id: job_id.clone(),
        status: entry.status,
        message: Some(entry.message.clone()),
    })
}

/// Maps a queue acceptance failure to a protocol error message.
fn queue_error_response(request_id: Option<String>, error: QueueError) -> ServerMessage {
    let error_code = match error {
        QueueError::DuplicateJobId => ErrorCode::JobDuplicated,
        QueueError::DuplicateBatchId => ErrorCode::BatchDuplicated,
    };

    ServerMessage::Error {
        request_id,
        error_code,
        message: error.to_string(),
    }
}

/// Maps a task field validation failure to a WebSocket protocol error message.
fn job_validation_error_response(
    request_id: Option<String>,
    error: JobValidationError,
) -> ServerMessage {
    let error_code = match error {
        JobValidationError::FileTooLarge => ErrorCode::FileTooLarge,
        JobValidationError::MissingRawData
        | JobValidationError::RawFileUrlNotAllowed
        | JobValidationError::RawPaperNotAllowed
        | JobValidationError::RawCopiesNotAllowed
        | JobValidationError::MissingFileUrl
        | JobValidationError::FileRawDataNotAllowed
        | JobValidationError::InvalidRawData
        | JobValidationError::InvalidPages => ErrorCode::InvalidMessage,
    };

    ServerMessage::Error {
        request_id,
        error_code,
        message: error.to_string(),
    }
}

/// Maps a print backend error to a WebSocket protocol error message.
fn print_error_response(request_id: Option<String>, error: PrintError) -> ServerMessage {
    let error_code = match error {
        PrintError::PrinterNotFound(_) => ErrorCode::PrinterNotFound,
        PrintError::PaperNotFound(_) => ErrorCode::PaperNotFound,
        PrintError::UnsupportedPlatform | PrintError::CommandFailed { .. } => {
            ErrorCode::PrintFailed
        }
    };

    ServerMessage::Error {
        request_id,
        error_code,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        config::{AgentConfig, SecurityConfig, ServiceConfig},
        logs::TaskLogEntry,
        printing::{
            PaperInfo, PrintBackend, PrintOptions, PrintResult, PrintSubmission, PrinterInfo,
            RawPrintOptions,
        },
        protocol::{ErrorCode, JobStatus, ServerMessage},
        server::{configured_addr, is_client_ip_allowed_for_state, is_ws_origin_allowed},
        state::AgentState,
    };
    use axum::{
        body::Body,
        extract::connect_info::ConnectInfo,
        http::{Method, Request, StatusCode},
    };
    use std::{
        collections::HashSet,
        net::{IpAddr, Ipv4Addr, SocketAddr},
        path::Path,
    };
    use tower::ServiceExt;

    #[test]
    fn router_builds_with_state() {
        let _router = super::router(AgentState::new(AgentConfig::default()));
    }

    #[tokio::test]
    async fn rest_routes_are_not_exposed() {
        for path in ["/health", "/printers", "/config", "/logs", "/print/test"] {
            let response = super::router(AgentState::new(AgentConfig::default()))
                .oneshot(
                    Request::builder()
                        .method(Method::GET)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[test]
    fn configured_addr_binds_all_interfaces_and_uses_configured_port() {
        let config = AgentConfig {
            service: ServiceConfig {
                host: "127.0.0.1".to_string(),
                port: 19001,
            },
            ..AgentConfig::default()
        };

        let addr = configured_addr(&config).unwrap();

        assert_eq!(addr.to_string(), "127.0.0.1:19001");
    }

    #[test]
    fn status_event_for_connection_filters_unaccepted_jobs() {
        let mut accepted = HashSet::new();
        accepted.insert("job-1".to_string());
        let matching = TaskLogEntry {
            timestamp: "2026-07-04T00:00:00Z".to_string(),
            request_id: Some("request-1".to_string()),
            batch_id: None,
            job_id: Some("job-1".to_string()),
            origin: None,
            status: JobStatus::Printing,
            message: "printing".to_string(),
        };
        let other = TaskLogEntry {
            job_id: Some("job-2".to_string()),
            ..matching.clone()
        };

        assert_eq!(
            super::status_message_for_connection(&matching, &accepted),
            Some(ServerMessage::JobStatus {
                request_id: Some("request-1".to_string()),
                job_id: "job-1".to_string(),
                status: JobStatus::Printing,
                message: Some("printing".to_string()),
            })
        );
        assert_eq!(
            super::status_message_for_connection(&other, &accepted),
            None
        );
    }

    #[test]
    fn job_status_message_serializes_submitted_status() {
        let json = serde_json::to_string(&ServerMessage::JobStatus {
            request_id: Some("request-1".to_string()),
            job_id: "job-1".to_string(),
            status: JobStatus::Submitted,
            message: Some("submitted to system print queue".to_string()),
        })
        .unwrap();

        assert!(json.contains(r#""status":"submitted""#));
        assert!(!json.contains(r#""status":"success""#));
    }

    #[tokio::test]
    async fn websocket_get_printers_list_marks_configured_default_printer() {
        let mut config = AgentConfig::default();
        config.printing.default_printer = Some("Zebra ZD421".to_string());
        let state = AgentState::with_printing(
            config,
            Box::new(ListingPrintBackend {
                printers: vec![
                    PrinterInfo {
                        name: "Windows system default".to_string(),
                        is_default: true,
                        dpi: None,
                        port: None,
                        is_local: None,
                        is_network: None,
                        is_virtual: None,
                    },
                    PrinterInfo {
                        name: "Zebra ZD421".to_string(),
                        is_default: false,
                        dpi: Some(203),
                        port: Some("usb://Zebra/ZD421".to_string()),
                        is_local: Some(true),
                        is_network: Some(false),
                        is_virtual: Some(false),
                    },
                ],
                papers: vec![],
                trays: vec![],
                media_types: vec![],
            }),
        );

        let outcome = super::handle_client_text(
            &state,
            r#"{"type":"get_printers_list","request_id":"REQ-PRINTERS"}"#,
        )
        .await;

        assert_eq!(
            outcome.response,
            ServerMessage::PrintersList {
                request_id: "REQ-PRINTERS".to_string(),
                printers: vec![
                    PrinterInfo {
                        name: "Windows system default".to_string(),
                        is_default: false,
                        dpi: None,
                        port: None,
                        is_local: None,
                        is_network: None,
                        is_virtual: None,
                    },
                    PrinterInfo {
                        name: "Zebra ZD421".to_string(),
                        is_default: true,
                        dpi: Some(203),
                        port: Some("usb://Zebra/ZD421".to_string()),
                        is_local: Some(true),
                        is_network: Some(false),
                        is_virtual: Some(false),
                    },
                ],
            }
        );
    }

    #[tokio::test]
    async fn websocket_get_printer_info_returns_backend_papers() {
        let state = AgentState::with_printing(
            AgentConfig::default(),
            Box::new(ListingPrintBackend {
                printers: vec![PrinterInfo {
                    name: "Zebra ZD421".to_string(),
                    is_default: true,
                    dpi: Some(203),
                    port: Some("usb://Zebra/ZD421".to_string()),
                    is_local: Some(true),
                    is_network: Some(false),
                    is_virtual: Some(false),
                }],
                papers: vec![PaperInfo {
                    id: "label_60x40".to_string(),
                    name: "60 x 40 mm".to_string(),
                    width_mm: 60.0,
                    height_mm: 40.0,
                }],
                trays: vec![crate::printing::PrinterTrayInfo {
                    id: "tray-1".to_string(),
                    name: "Tray 1".to_string(),
                }],
                media_types: vec![crate::printing::PrinterMediaTypeInfo {
                    id: "thermal-label".to_string(),
                    name: "Thermal Label".to_string(),
                }],
            }),
        );

        let outcome = super::handle_client_text(
            &state,
            r#"{"type":"get_printer_info","request_id":"REQ-INFO","printer_name":"Zebra ZD421"}"#,
        )
        .await;

        assert_eq!(
            outcome.response,
            ServerMessage::PrinterInfo {
                request_id: "REQ-INFO".to_string(),
                printer: super::PrinterDetails {
                    name: "Zebra ZD421".to_string(),
                    is_default: true,
                    dpi: Some(203),
                    port: Some("usb://Zebra/ZD421".to_string()),
                    is_local: Some(true),
                    is_network: Some(false),
                    is_virtual: Some(false),
                    papers: vec![PaperInfo {
                        id: "label_60x40".to_string(),
                        name: "60 x 40 mm".to_string(),
                        width_mm: 60.0,
                        height_mm: 40.0,
                    }],
                    current_paper: None,
                    trays: vec![crate::printing::PrinterTrayInfo {
                        id: "tray-1".to_string(),
                        name: "Tray 1".to_string(),
                    }],
                    media_types: vec![crate::printing::PrinterMediaTypeInfo {
                        id: "thermal-label".to_string(),
                        name: "Thermal Label".to_string(),
                    }],
                },
            }
        );
    }

    #[tokio::test]
    async fn websocket_get_print_queue_returns_pending_jobs() {
        let state = AgentState::new(AgentConfig::default());
        state
            .queue
            .lock()
            .await
            .accept_job(
                "REQ-QUEUE-ITEM".to_string(),
                crate::protocol::PrintJobInput {
                    job_id: "JOB-QUEUE-ITEM".to_string(),
                    format: crate::protocol::SupportedFormat::Pdf,
                    printer_name: None,
                    file_url: Some("https://example.com/label.pdf".to_string()),
                    data_base64: None,
                    copies: Some(1),
                    paper: None,
                    scaling: Default::default(),
                    pages: None,
                },
            )
            .unwrap();

        let outcome = super::handle_client_text(
            &state,
            r#"{"type":"get_print_queue","request_id":"REQ-QUEUE"}"#,
        )
        .await;

        assert_eq!(
            outcome.response,
            ServerMessage::PrintQueue {
                request_id: "REQ-QUEUE".to_string(),
                jobs: vec![super::PrintQueueJobInfo {
                    request_id: "REQ-QUEUE-ITEM".to_string(),
                    batch_id: None,
                    job_id: "JOB-QUEUE-ITEM".to_string(),
                    status: JobStatus::Queued,
                    message: Some("queued".to_string()),
                }],
            }
        );
    }

    #[tokio::test]
    async fn websocket_rejects_the_removed_html_format() {
        let state = AgentState::new(AgentConfig::default());
        let outcome = super::handle_client_text(
            &state,
            r#"{"type":"print","request_id":"REQ-HTML","job_id":"JOB-HTML","format":"html","file_url":"https://example.com/label.html","copies":1}"#,
        )
        .await;

        assert!(matches!(
            outcome.response,
            ServerMessage::Error {
                error_code: ErrorCode::InvalidMessage,
                ..
            }
        ));
        assert!(state.queue.lock().await.pending_jobs().is_empty());
    }

    struct ListingPrintBackend {
        printers: Vec<PrinterInfo>,
        papers: Vec<PaperInfo>,
        trays: Vec<crate::printing::PrinterTrayInfo>,
        media_types: Vec<crate::printing::PrinterMediaTypeInfo>,
    }

    impl PrintBackend for ListingPrintBackend {
        fn list_printers(&self) -> PrintResult<Vec<PrinterInfo>> {
            Ok(self.printers.clone())
        }

        fn list_papers(&self, _printer_name: &str) -> PrintResult<Vec<PaperInfo>> {
            Ok(self.papers.clone())
        }

        fn list_trays(
            &self,
            _printer_name: &str,
        ) -> PrintResult<Vec<crate::printing::PrinterTrayInfo>> {
            Ok(self.trays.clone())
        }

        fn list_media_types(
            &self,
            _printer_name: &str,
        ) -> PrintResult<Vec<crate::printing::PrinterMediaTypeInfo>> {
            Ok(self.media_types.clone())
        }

        fn print_pdf(&self, _path: &Path, _options: &PrintOptions) -> PrintResult<PrintSubmission> {
            Ok(mock_submission())
        }

        fn print_raw(
            &self,
            _data: &[u8],
            _options: &RawPrintOptions,
        ) -> PrintResult<PrintSubmission> {
            Ok(mock_submission())
        }
    }

    fn mock_submission() -> PrintSubmission {
        PrintSubmission {
            submitted_at: "2026-07-06T00:00:00Z".to_string(),
            backend: "mock".to_string(),
            system_job_id: None,
            tracking_supported: false,
        }
    }

    #[tokio::test]
    async fn ws_origin_gate_allows_only_zipasgo_websites() {
        let config = AgentConfig {
            security: SecurityConfig {
                allowed_origins: vec!["http://localhost:5173".to_string()],
                allowed_ips: vec!["127.0.0.1".to_string()],
            },
            ..AgentConfig::default()
        };
        let state = AgentState::new(config);

        assert!(is_ws_origin_allowed(&state, Some("https://my.zipasgo.com")).await);
        assert!(!is_ws_origin_allowed(&state, Some("http://localhost:5173")).await);
        assert!(!is_ws_origin_allowed(&state, None).await);
    }

    #[tokio::test]
    async fn client_ip_gate_allows_loopback_even_when_missing_from_config() {
        let config = AgentConfig {
            security: SecurityConfig {
                allowed_origins: Vec::new(),
                allowed_ips: Vec::new(),
            },
            ..AgentConfig::default()
        };
        let state = AgentState::new(config);

        assert!(
            is_client_ip_allowed_for_state(&state, IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))).await
        );
    }

    #[tokio::test]
    async fn client_ip_gate_uses_single_ip_and_cidr_entries() {
        let config = AgentConfig {
            security: SecurityConfig {
                allowed_origins: Vec::new(),
                allowed_ips: vec![
                    "127.0.0.1".to_string(),
                    "192.168.1.0/24".to_string(),
                    "10.0.0.8".to_string(),
                ],
            },
            ..AgentConfig::default()
        };
        let state = AgentState::new(config);

        assert!(
            is_client_ip_allowed_for_state(&state, IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)))
                .await
        );
        assert!(
            is_client_ip_allowed_for_state(&state, IpAddr::V4(Ipv4Addr::new(10, 0, 0, 8))).await
        );
        assert!(
            !is_client_ip_allowed_for_state(&state, IpAddr::V4(Ipv4Addr::new(192, 168, 2, 20)))
                .await
        );
    }

    #[tokio::test]
    async fn websocket_route_rejects_disallowed_client_ip() {
        let config = AgentConfig {
            security: SecurityConfig {
                allowed_origins: Vec::new(),
                allowed_ips: vec!["127.0.0.1".to_string()],
            },
            ..AgentConfig::default()
        };
        let app = super::router(AgentState::new(config));
        let mut request = Request::builder()
            .method(Method::GET)
            .uri("/ws")
            .body(Body::empty())
            .unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 20], 50000))));

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}
