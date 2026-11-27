use crate::agent_wire::{self, Connection, Reply, Request, TIMEOUT};
use egui::Context;
use std::{
    fs,
    io::{self, BufReader},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};
use uuid::Uuid;

pub struct Incoming {
    pub request: Request,
    pub reply: SyncSender<Reply>,
}

pub struct AgentBridge {
    path: PathBuf,
    _lock: fs::File,
    stop: Arc<AtomicBool>,
    pub inbox: Receiver<Incoming>,
}

impl AgentBridge {
    pub fn start(ctx: Context) -> io::Result<Self> {
        Self::start_at(ctx, agent_wire::descriptor_path())
    }

    pub(crate) fn start_at(ctx: Context, path: PathBuf) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let token = Uuid::new_v4();
        let descriptor = Connection {
            port: listener.local_addr()?.port(),
            token,
        };
        let directory = path.parent().unwrap();
        fs::create_dir_all(directory)?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.try_lock().map_err(|_| {
            io::Error::new(
                io::ErrorKind::AddrInUse,
                "Otra ventana del editor ya está compartiendo una pista.",
            )
        })?;
        let temporary = directory.join(format!("chart-agent-{token}.tmp"));
        fs::write(&temporary, serde_json::to_vec(&descriptor)?)?;
        let published = fs::rename(&temporary, &path);
        let _ = fs::remove_file(&temporary);
        published?;

        let (sender, inbox) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let task_stop = Arc::clone(&stop);
        let bridge = Self {
            path,
            _lock: lock,
            stop,
            inbox,
        };
        thread::Builder::new()
            .name("chart-agent".into())
            .spawn(move || {
                while !task_stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => handle(stream, token, &ctx, &sender),
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(35));
                        }
                        Err(_) => break,
                    }
                }
            })?;
        Ok(bridge)
    }
}

impl Drop for AgentBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_file(&self.path);
    }
}

fn handle(mut stream: TcpStream, token: Uuid, ctx: &Context, sender: &SyncSender<Incoming>) {
    let result = (|| -> Reply {
        stream
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        let line = agent_wire::read_line(BufReader::new(&stream))
            .map_err(|e| e.to_string())?
            .ok_or("Solicitud vacía.")?;
        let request: Request = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        if request.token != token {
            return Err("La conexión del editor cambió. Repite la llamada.".into());
        }
        let (reply, response) = mpsc::sync_channel(1);
        sender
            .try_send(Incoming { request, reply })
            .map_err(|_| "El editor no está disponible.")?;
        ctx.request_repaint();
        response
            .recv_timeout(TIMEOUT)
            .map_err(|_| "El editor no respondió a tiempo.")?
    })();
    let _ = agent_wire::write_line(&mut stream, &result);
}
