//! Llamadas de voz de WhatsApp (feature `voip` de whatsapp-rust).
//!
//! - Audio: la librería pide PCM de 16 kHz, mono, i16, en bloques de EXACTAMENTE 60 ms (960 muestras);
//!   un bloque de otro tamaño lo descarta sin avisar (y al otro lado sale "Reconectando…").
//!   Micrófono y altavoz se manejan con procesos `gst-launch-1.0` (PulseAudio/PipeWire del sistema):
//!   `autoaudiosrc → S16LE 16 kHz mono → stdout` y `stdin → S16LE 16 kHz mono → autoaudiosink`.
//! - Estado para la interfaz: `Estado::llamada` (quién, entrante/saliente, fase, inicio, silencio).
//! - Una sola llamada a la vez (como WhatsApp Web).
//!
//! Videollamadas: la librería transporta H.264 ya codificado; la cámara y la pantalla están en
//! `videollamada.rs` (x264enc / avdec_h264 con gst-launch).

use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use whatsapp_rust::Client;
use whatsapp_rust::voip::{CallEvent, CallHandle, KeyframeUrgency, VideoState, VideoUpgradeToken};
use whatsapp_rust::wacore::types::call::{CallAction, IncomingCall};

use crate::estado::{self, Compartido, EstadoLlamada};

/// Muestras por bloque del micrófono: 60 ms a 16 kHz (MIC_FRAME_SAMPLES de wacore).
const BLOQUE: usize = 960;

/// Llamada entrante que suena (para contestar o rechazar).
static ENTRANTE: Mutex<Option<IncomingCall>> = Mutex::new(None);
/// Llamada en curso.
static ACTUAL: Mutex<Option<CallHandle>> = Mutex::new(None);
/// Petición del otro para pasar a videollamada (se acepta al encender la cámara).
static PETICION_VIDEO: Mutex<Option<VideoUpgradeToken>> = Mutex::new(None);
/// El video se encendió solo para compartir pantalla (la cámara estaba apagada): al dejar de
/// compartir se apaga el video en vez de volver a la cámara.
static VIDEO_SOLO_PANTALLA: AtomicBool = AtomicBool::new(false);
/// Se colgó mientras la llamada todavía se estaba estableciendo: al terminar de hacerlo, se corta.
static CANCELADA: AtomicBool = AtomicBool::new(false);
/// Procesos de micrófono y altavoz de la llamada en curso.
static AUDIO: Mutex<Option<Audio>> = Mutex::new(None);

struct Audio {
    procesos: Vec<Child>,
}

impl Drop for Audio {
    fn drop(&mut self) {
        for p in &mut self.procesos {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
}

/// Arranca micrófono y altavoz. Devuelve (fuente para la librería, sumidero para la librería).
fn abrir_audio() -> Result<(async_channel::Receiver<Vec<i16>>, async_channel::Sender<Vec<i16>>), String> {
    let caps = "audio/x-raw,format=S16LE,rate=16000,channels=1,layout=interleaved";
    // Micrófono → stdout.
    let mut mic = crate::sistema::programa("gst-launch-1.0")
        .args(["-q", "autoaudiosrc", "!", "audioconvert", "!", "audioresample", "!", caps, "!", "fdsink", "fd=1", "sync=false"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir el micrófono (gst-launch-1.0): {e}"))?;
    // stdin → altavoz.
    let mut parlante = crate::sistema::programa("gst-launch-1.0")
        .args([
            "-q", "fdsrc", "fd=0", "!", "rawaudioparse", "use-sink-caps=false", "format=pcm", "pcm-format=s16le",
            "sample-rate=16000", "num-channels=1", "!", "audioconvert", "!", "audioresample", "!", "autoaudiosink", "sync=false",
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir el altavoz (gst-launch-1.0): {e}"))?;

    let (tx_mic, rx_mic) = async_channel::bounded::<Vec<i16>>(8);
    let (tx_parlante, rx_parlante) = async_channel::bounded::<Vec<i16>>(50);

    if let Some(mut salida) = mic.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = vec![0u8; BLOQUE * 2];
            while salida.read_exact(&mut buf).is_ok() {
                let muestras: Vec<i16> = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                // Si la llamada no consume, se descarta (VoIP tolera pérdidas).
                if tx_mic.is_closed() {
                    break;
                }
                let _ = tx_mic.try_send(muestras);
            }
        });
    }
    if let Some(mut entrada) = parlante.stdin.take() {
        std::thread::spawn(move || {
            while let Ok(muestras) = rx_parlante.recv_blocking() {
                let bytes: Vec<u8> = muestras.iter().flat_map(|m| m.to_le_bytes()).collect();
                if entrada.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
    }
    *AUDIO.lock().unwrap() = Some(Audio { procesos: vec![mic, parlante] });
    Ok((rx_mic, tx_parlante))
}

fn cerrar_audio() {
    *AUDIO.lock().unwrap() = None;
}

fn poner_estado(estado: &Compartido, l: Option<EstadoLlamada>) {
    estado.lock().unwrap().llamada = l;
    estado::redibujar();
}

fn cambiar_fase(estado: &Compartido, fase: &str, conectada: bool) {
    let mut e = estado.lock().unwrap();
    if let Some(l) = e.llamada.as_mut() {
        l.fase = fase.to_string();
        if conectada && l.inicio.is_none() {
            l.inicio = Some(Instant::now());
        }
    }
    drop(e);
    estado::redibujar();
}

/// Sigue la llamada en curso: actualiza la fase y limpia todo al terminar.
fn vigilar(handle: CallHandle, estado: Compartido) {
    // Registro de eventos de la llamada (para saber por qué se corta).
    let motivo: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    if let Some(mut eventos) = handle.take_events() {
        let motivo = motivo.clone();
        let estado_ev = estado.clone();
        let h_ev = handle.clone();
        tokio::spawn(async move {
            while let Ok(ev) = eventos.recv().await {
                if let CallEvent::PeerVideoStateChanged { state, upgrade_token, orientation, .. } = &ev {
                    log::info!("llamada: video del otro → {state:?} (orientación {orientation:?})");
                    // El otro no aceptó el video que pedí para compartir pantalla: se deja de compartir.
                    let parar_pantalla = {
                    let mut parar_pantalla = false;
                    let mut e = estado_ev.lock().unwrap();
                    if let Some(l) = e.llamada.as_mut() {
                        match state {
                            VideoState::UpgradeRequest | VideoState::UpgradeRequestV2 => {
                                if let Some(t) = upgrade_token {
                                    *PETICION_VIDEO.lock().unwrap() = Some(*t);
                                }
                                if l.camara || l.compartiendo {
                                    // Ya mando video (cámara o pantalla): se acepta solo.
                                    l.peticion_video = false;
                                } else {
                                    l.peticion_video = true;
                                }
                                l.video_remoto = true;
                            }
                            VideoState::Enabled | VideoState::UpgradeAccept => {
                                l.video_remoto = true;
                                l.peticion_video = false;
                                crate::videollamada::pedir_clave();
                            }
                            VideoState::Stopped
                            | VideoState::Disabled
                            | VideoState::Paused
                            | VideoState::UpgradeCancel
                            | VideoState::UpgradeCancelByTimeout => {
                                l.video_remoto = false;
                                l.peticion_video = false;
                                *PETICION_VIDEO.lock().unwrap() = None;
                                crate::videollamada::olvidar_remoto();
                            }
                            VideoState::UpgradeReject | VideoState::UpgradeRejectByTimeout => {
                                if l.compartiendo && VIDEO_SOLO_PANTALLA.load(Ordering::Relaxed) {
                                    l.compartiendo = false;
                                    parar_pantalla = true;
                                }
                                e.aviso = Some("No aceptó la videollamada".into());
                            }
                            _ => {}
                        }
                    }
                    parar_pantalla
                    };
                    if parar_pantalla && VIDEO_SOLO_PANTALLA.swap(false, Ordering::Relaxed) {
                        crate::videollamada::cerrar_camara();
                        let _ = h_ev.stop_screen_share().await;
                        let _ = h_ev.stop_video().await;
                    }
                    estado::redibujar();
                    continue;
                }
                let texto = format!("{ev:?}");
                if texto.starts_with("RtcpReceived") {
                    continue;
                }
                log::info!("llamada evento: {}", texto.chars().take(300).collect::<String>());
                let fallo = if texto.starts_with("RelayAllocateFailed") || texto.starts_with("RelayAllocateTimedOut") {
                    Some("no se pudo conectar con el servidor de llamadas")
                } else if texto.starts_with("MediaSetupFailed") {
                    Some("falló el audio de la llamada")
                } else if texto.starts_with("RelayReconnectTimedOut") {
                    Some("se perdió la conexión")
                } else {
                    None
                };
                if let Some(f) = fallo {
                    *motivo.lock().unwrap() = Some(f.to_string());
                }
            }
        });
    }
    tokio::spawn(async move {
        let h2 = handle.clone();
        let e2 = estado.clone();
        let vigia = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(400)).await;
                // El decodificador necesita un cuadro clave para mostrar el video del otro.
                if crate::videollamada::tomar_pedido_clave() {
                    h2.request_peer_keyframe(KeyframeUrgency::Immediate);
                }
                let fase = format!("{:?}", h2.phase());
                let (texto, conectada) = if h2.media_connected() || fase.contains("Active") {
                    ("", true)
                } else if fase.contains("Ringing") {
                    ("Sonando…", false)
                } else if fase.contains("Connecting") {
                    ("Conectando…", false)
                } else if fase.contains("Ended") {
                    break;
                } else {
                    ("Llamando…", false)
                };
                cambiar_fase(&e2, texto, conectada);
            }
        });
        handle.wait_ended().await;
        vigia.abort();
        log::info!("llamada terminada: fase={:?} stats={:?}", handle.phase(), handle.media_stats());
        cerrar_audio();
        crate::videollamada::cerrar_todo();
        VIDEO_SOLO_PANTALLA.store(false, Ordering::Relaxed);
        *PETICION_VIDEO.lock().unwrap() = None;
        *ACTUAL.lock().unwrap() = None;
        let fin = estado.lock().unwrap().llamada.as_ref().map(|l| (l.jid.clone(), l.entrante, l.video, l.inicio));
        if let Some((jid, entrante, video, inicio)) = fin {
            let duracion = inicio.map(|i| i.elapsed().as_secs() as i64).unwrap_or(0);
            let mut e = estado.lock().unwrap();
            // La entrante ya se apuntó al empezar a sonar: se completa en vez de repetirla.
            let ts = chrono::Utc::now().timestamp();
            match e.llamada_reciente_mut(&jid, ts, duracion + 300).filter(|l| l.entrante && entrante) {
                Some(l) => {
                    l.duracion = duracion;
                    l.perdida = inicio.is_none();
                }
                None => e.agregar_llamada(estado::Llamada { jid, ts, entrante, video, perdida: false, duracion }),
            }
            e.aviso = Some(match motivo.lock().unwrap().take() {
                Some(m) if inicio.is_none() => format!("Llamada finalizada: {m}"),
                _ => "Llamada finalizada".into(),
            });
        }
        poner_estado(&estado, None);
    });
}

/// Evento `IncomingCall`: si es una oferta 1:1, la deja sonando; si el otro cuelga, la quita.
/// Devuelve `true` si la consumió.
pub fn al_recibir(estado: &Compartido, inc: &IncomingCall) -> bool {
    match &inc.action {
        CallAction::Offer { is_video, group_jid, call_creator, .. } => {
            if group_jid.is_some() || ACTUAL.lock().unwrap().is_some() {
                return false;
            }
            let jid = {
                let e = estado.lock().unwrap();
                e.normalizar(&call_creator.to_non_ad_string())
            };
            *ENTRANTE.lock().unwrap() = Some(inc.clone());
            poner_estado(
                estado,
                Some(EstadoLlamada { jid, entrante: true, video: *is_video, fase: "Llamada entrante".into(), ..Default::default() }),
            );
            true
        }
        CallAction::Terminate { .. } | CallAction::Reject { .. } => {
            let sonando = ENTRANTE.lock().unwrap().take().is_some();
            if sonando && ACTUAL.lock().unwrap().is_none() {
                poner_estado(estado, None);
            }
            false
        }
        _ => false,
    }
}

/// Llamar a `jid` (voz; `video` se marca pero por ahora va solo con audio).
pub async fn llamar(client: Arc<Client>, estado: Compartido, jid: String, video: bool) -> Result<(), String> {
    if ACTUAL.lock().unwrap().is_some() || estado.lock().unwrap().llamada.is_some() {
        return Err("ya hay una llamada en curso".into());
    }
    CANCELADA.store(false, Ordering::SeqCst);
    let destino: whatsapp_rust::Jid = jid.parse().map_err(|_| "número no válido".to_string())?;
    poner_estado(
        &estado,
        Some(EstadoLlamada { jid: jid.clone(), entrante: false, video, fase: "Llamando…".into(), camara: video, video_remoto: video, ..Default::default() }),
    );
    let (fuente, sumidero) = match abrir_audio() {
        Ok(a) => a,
        Err(e) => {
            poner_estado(&estado, None);
            return Err(e);
        }
    };
    let voip = client.voip();
    log::info!("llamada saliente a {jid} (video={video})");
    let mut saliente = voip.call(&destino).audio(fuente, sumidero);
    if video {
        match crate::videollamada::abrir_camara() {
            Ok(cam) => saliente = saliente.video(cam, crate::videollamada::pantalla()),
            Err(e) => {
                log::warn!("videollamada sin cámara: {e}");
                if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
                    l.camara = false;
                }
                avisar(&estado, format!("No se pudo encender la cámara: {e}"));
            }
        }
    }
    match saliente.start().await {
        Ok(h) => {
            log::info!("llamada {} iniciada, fase={:?}", h.call_id(), h.phase());
            *ACTUAL.lock().unwrap() = Some(h.clone());
            if CANCELADA.swap(false, Ordering::SeqCst) {
                // Se colgó antes de que terminara de salir: sin esto le seguiría sonando al otro.
                let _ = h.terminate().await;
            }
            vigilar(h, estado);
            Ok(())
        }
        Err(e) => {
            log::warn!("llamada a {jid} falló al empezar: {e:?}");
            cerrar_audio();
            crate::videollamada::cerrar_todo();
            poner_estado(&estado, None);
            Err(format!("no se pudo llamar: {e}"))
        }
    }
}

/// Contestar la llamada entrante.
pub async fn contestar(client: Arc<Client>, estado: Compartido) -> Result<(), String> {
    let Some(inc) = ENTRANTE.lock().unwrap().take() else { return Err("la llamada ya terminó".into()) };
    CANCELADA.store(false, Ordering::SeqCst);
    cambiar_fase(&estado, "Conectando…", false);
    let (fuente, sumidero) = match abrir_audio() {
        Ok(a) => a,
        Err(e) => {
            // Sin micrófono o altavoz no se puede hablar: se cuelga en vez de dejar la ventana trabada.
            poner_estado(&estado, None);
            let _ = client.voip().reject(&inc).await;
            return Err(e);
        }
    };
    let voip = client.voip();
    let es_video = matches!(&inc.action, CallAction::Offer { is_video: true, .. });
    let mut aceptar = voip.accept(&inc).audio(fuente, sumidero);
    let mut con_camara = false;
    if es_video {
        match crate::videollamada::abrir_camara() {
            Ok(cam) => {
                aceptar = aceptar.video(cam, crate::videollamada::pantalla());
                con_camara = true;
            }
            Err(e) => avisar(&estado, format!("No se pudo encender la cámara: {e}")),
        }
    }
    match aceptar.start().await {
        Ok(h) => {
            if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
                l.entrante = true;
                l.camara = con_camara;
                l.video_remoto = es_video;
            }
            *ACTUAL.lock().unwrap() = Some(h.clone());
            if CANCELADA.swap(false, Ordering::SeqCst) {
                let _ = h.terminate().await;
            }
            vigilar(h, estado);
            Ok(())
        }
        Err(e) => {
            cerrar_audio();
            crate::videollamada::cerrar_todo();
            poner_estado(&estado, None);
            Err(format!("no se pudo contestar: {e}"))
        }
    }
}

/// Rechazar la llamada entrante.
pub async fn rechazar(client: Arc<Client>, estado: Compartido) -> Result<(), String> {
    let inc = ENTRANTE.lock().unwrap().take();
    poner_estado(&estado, None);
    if let Some(inc) = inc {
        client.voip().reject(&inc).await.map_err(|e| format!("{e}"))?;
    }
    Ok(())
}

/// Colgar la llamada en curso (o cancelar la que está sonando).
pub async fn colgar(client: Arc<Client>, estado: Compartido) -> Result<(), String> {
    let h = ACTUAL.lock().unwrap().clone();
    match h {
        Some(h) => {
            let _ = h.terminate().await;
            Ok(())
        }
        None => {
            CANCELADA.store(true, Ordering::SeqCst);
            rechazar(client, estado).await
        }
    }
}

/// Silenciar / activar el micrófono.
pub async fn silenciar(estado: Compartido, silencio: bool) -> Result<(), String> {
    let h = ACTUAL.lock().unwrap().clone();
    if let Some(h) = h {
        h.set_muted(silencio).await.map_err(|e| format!("{e}"))?;
        if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
            l.silenciado = silencio;
        }
        estado::redibujar();
    }
    Ok(())
}

fn avisar(estado: &Compartido, texto: String) {
    estado.lock().unwrap().aviso = Some(texto);
    estado::redibujar();
}

/// Ejecuta trabajo que bloquea (lanzar GStreamer y esperar que arranque) fuera del hilo async.
async fn en_hilo<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| format!("{e}"))?
}

/// Conecta a la llamada una fuente de video ya abierta (cámara o pantalla): si el otro pidió
/// videollamada se acepta; si la llamada ya es de video (yo la apagué, o el otro tiene la suya
/// encendida) se reanuda; si es de voz, se pide pasar a video.
async fn conectar_video(h: &CallHandle, fuente: async_channel::Receiver<Vec<u8>>) -> Result<(), String> {
    let pantalla = crate::videollamada::pantalla();
    let peticion = PETICION_VIDEO.lock().unwrap().take();
    let (yo, otro) = h.video_states().unwrap_or((VideoState::Disabled, VideoState::Disabled));
    log::info!("llamada: encender video (yo={yo:?}, otro={otro:?}, petición={})", peticion.is_some());
    let res = match peticion {
        Some(t) => h.accept_video(t, fuente, pantalla).await,
        None if yo == VideoState::Stopped || otro == VideoState::Enabled => h.resume_video(fuente, pantalla).await,
        None => h.start_video(fuente, pantalla).await,
    };
    res.map_err(|e| format!("{e}"))
}

/// Apaga el video que mando (cámara o pantalla) y deja de compartir.
async fn apagar_video(h: &CallHandle, estado: &Compartido) {
    VIDEO_SOLO_PANTALLA.store(false, Ordering::Relaxed);
    crate::videollamada::cerrar_camara();
    let _ = h.stop_video().await;
    if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
        l.camara = false;
        l.compartiendo = false;
    }
    estado::redibujar();
}

/// Encender / apagar mi cámara durante la llamada. Si el otro pidió videollamada, encenderla la acepta.
/// Si estoy compartiendo pantalla: encender la cámara reemplaza a la pantalla; apagarla apaga el video.
pub async fn camara(estado: Compartido, encender: bool) -> Result<(), String> {
    let Some(h) = ACTUAL.lock().unwrap().clone() else { return Err("no hay llamada en curso".into()) };
    let compartiendo = estado.lock().unwrap().llamada.as_ref().is_some_and(|l| l.compartiendo);
    if compartiendo {
        if let Err(e) = h.stop_screen_share().await {
            log::info!("llamada: stop_screen_share: {e}");
        }
        if !encender {
            apagar_video(&h, &estado).await;
            log::info!("llamada: video apagado (estaba compartiendo pantalla)");
            return Ok(());
        }
        // Mismo canal de video: solo se cambia la fuente de la pantalla a la cámara.
        if let Err(e) = en_hilo(|| crate::videollamada::cambiar_fuente(false)).await {
            apagar_video(&h, &estado).await;
            return Err(e);
        }
        VIDEO_SOLO_PANTALLA.store(false, Ordering::Relaxed);
        if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
            l.camara = true;
            l.compartiendo = false;
        }
        estado::redibujar();
        return Ok(());
    }
    if encender {
        let cam = crate::videollamada::abrir_camara()?;
        if let Err(e) = conectar_video(&h, cam).await {
            crate::videollamada::cerrar_camara();
            return Err(e);
        }
        log::info!("llamada: cámara encendida");
    } else {
        crate::videollamada::cerrar_camara();
        let _ = h.stop_video().await;
        log::info!("llamada: cámara apagada");
    }
    if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
        l.camara = encender;
        if encender {
            l.peticion_video = false;
        }
    }
    estado::redibujar();
    Ok(())
}

/// Compartir mi pantalla en la llamada (`on`) o dejar de compartir.
///
/// La pantalla sale por el MISMO canal de video que la cámara: si la cámara está encendida solo se
/// cambia la fuente de GStreamer (sin renegociar nada); si la llamada es de voz o la cámara está
/// apagada, se enciende el video directamente con la pantalla (start/resume/accept_video).
/// `start_screen_share` / `stop_screen_share` de la librería solo existen para llamadas de GRUPO
/// (en 1:1 devuelven "call is not an active group call"): se llaman y su error se ignora.
pub async fn compartir_pantalla(estado: Compartido, on: bool) -> Result<(), String> {
    let Some(h) = ACTUAL.lock().unwrap().clone() else { return Err("no hay llamada en curso".into()) };
    let (camara, compartiendo) =
        estado.lock().unwrap().llamada.as_ref().map(|l| (l.camara, l.compartiendo)).unwrap_or((false, false));
    if on == compartiendo {
        return Ok(());
    }
    if on {
        if camara && crate::videollamada::camara_encendida() {
            en_hilo(|| crate::videollamada::cambiar_fuente(true)).await?;
            VIDEO_SOLO_PANTALLA.store(false, Ordering::Relaxed);
        } else {
            let fuente = en_hilo(|| crate::videollamada::abrir_fuente(true)).await?;
            if let Err(e) = conectar_video(&h, fuente).await {
                crate::videollamada::cerrar_camara();
                return Err(e);
            }
            VIDEO_SOLO_PANTALLA.store(true, Ordering::Relaxed);
        }
        if let Err(e) = h.start_screen_share(None).await {
            log::info!("llamada: start_screen_share (solo grupos): {e}");
        }
        if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
            l.compartiendo = true;
            l.peticion_video = false;
        }
        log::info!("llamada: compartiendo pantalla");
    } else {
        if let Err(e) = h.stop_screen_share().await {
            log::info!("llamada: stop_screen_share (solo grupos): {e}");
        }
        if VIDEO_SOLO_PANTALLA.swap(false, Ordering::Relaxed) {
            // Era una llamada sin cámara: se apaga el video.
            apagar_video(&h, &estado).await;
        } else if let Err(e) = en_hilo(|| crate::videollamada::cambiar_fuente(false)).await {
            apagar_video(&h, &estado).await;
            return Err(format!("No se pudo volver a la cámara: {e}"));
        }
        if let Some(l) = estado.lock().unwrap().llamada.as_mut() {
            l.compartiendo = false;
        }
        log::info!("llamada: dejó de compartir pantalla");
    }
    estado::redibujar();
    Ok(())
}
