use crate::constants;
use crate::sync::MutexExt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tiny_http::{Request, Server};

pub(crate) type Handler = Arc<dyn Fn(Request) + Send + Sync>;

pub(crate) fn bind_addresses(tailnet: Option<Ipv4Addr>) -> Vec<IpAddr> {
    let mut addresses = vec![IpAddr::V4(Ipv4Addr::LOCALHOST)];
    if let Some(address) = tailnet.filter(|address| !address.is_loopback()) {
        addresses.push(IpAddr::V4(address));
    }
    addresses
}

pub(crate) struct Beacon {
    servers: Vec<Arc<Server>>,
    stop: Arc<AtomicBool>,
    threads: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl Beacon {
    pub(crate) fn serve(
        addresses: &[IpAddr],
        port: u16,
        handler: Handler,
    ) -> crate::error::Result<Self> {
        let beacon = Self {
            servers: Vec::new(),
            stop: Arc::new(AtomicBool::new(false)),
            threads: Mutex::new(Vec::new()),
        };
        addresses.iter().try_fold(beacon, |mut beacon, address| {
            beacon.listen(SocketAddr::new(*address, port), Arc::clone(&handler))?;
            Ok(beacon)
        })
    }

    fn listen(&mut self, address: SocketAddr, handler: Handler) -> crate::error::Result<()> {
        let server = Server::http(address)
            .map_err(|err| format!("cannot bind the beacon on {address}: {err}"))?;
        let server = Arc::new(server);
        let thread = {
            let server = Arc::clone(&server);
            let stop = Arc::clone(&self.stop);
            std::thread::spawn(move || serve(&server, &stop, &handler))
        };
        self.servers.push(server);
        self.threads.lock_or_recover().push(thread);
        Ok(())
    }

    pub(crate) fn local_addresses(&self) -> Vec<SocketAddr> {
        self.servers
            .iter()
            .filter_map(|server| server.server_addr().to_ip())
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn local_port(&self) -> Option<u16> {
        self.local_addresses().first().map(SocketAddr::port)
    }

    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        for handle in self.threads.lock_or_recover().drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for Beacon {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(server: &Server, stop: &AtomicBool, handler: &Handler) {
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match server.recv_timeout(constants::BEACON_TICK) {
            Ok(Some(request)) => {
                let handler = Arc::clone(handler);
                let spawned = std::thread::Builder::new()
                    .name("beacon-request".to_string())
                    .spawn(move || handler(request));
                if let Err(err) = spawned {
                    log::warn!("cannot handle a beacon request: {err}");
                }
            }
            Ok(None) => {}
            Err(err) => {
                log::warn!("beacon stopped: {err}");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tiny_http::Response;

    fn answering(text: &'static str) -> Handler {
        Arc::new(move |request: Request| {
            let _ = request.respond(Response::from_string(text));
        })
    }

    fn get(port: u16) -> Option<String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let mut response = agent
            .get(&format!("http://127.0.0.1:{port}/"))
            .call()
            .ok()?;
        response.body_mut().read_to_string().ok()
    }

    #[test]
    fn binds_loopback_and_the_tailnet_address() {
        let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let tailnet = Ipv4Addr::new(100, 64, 0, 1);
        assert_eq!(bind_addresses(None), vec![loopback]);
        assert_eq!(
            bind_addresses(Some(tailnet)),
            vec![loopback, IpAddr::V4(tailnet)]
        );
        assert_eq!(bind_addresses(Some(Ipv4Addr::LOCALHOST)), vec![loopback]);
    }

    #[test]
    fn a_failed_bind_releases_the_listeners_already_started() {
        let port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let addresses = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)),
        ];
        let err = Beacon::serve(&addresses, port, answering("hi"))
            .err()
            .unwrap();
        assert!(err.to_string().contains("203.0.113.9"), "got {err}");
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let beacon = loop {
            match Beacon::serve(&addresses[..1], port, answering("hi")) {
                Ok(beacon) => break beacon,
                Err(err) if std::time::Instant::now() >= deadline => {
                    panic!("port not released: {err}")
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        assert_eq!(beacon.local_port(), Some(port));
    }

    #[test]
    fn stops_serving_after_stop() {
        let beacon = Beacon::serve(&[IpAddr::V4(Ipv4Addr::LOCALHOST)], 0, answering("hi")).unwrap();
        let port = beacon.local_port().unwrap();
        assert_eq!(get(port).as_deref(), Some("hi"));
        beacon.stop();
        assert!(get(port).is_none());
    }
}
