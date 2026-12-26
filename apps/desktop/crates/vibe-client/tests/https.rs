//! A deployment: one https address for the web app and the server, behind a proxy that ends TLS.
//!
//! In a file of its own, because it changes which certificates the whole process trusts.

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::ServerConfig as TlsConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio_rustls::TlsAcceptor;
use vibe_client::{ConnectionStatus, RoomClient, ServerConfig};
use vibe_testkit::{TestServer, eventually};

struct Authority {
    pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Authority {
    fn new() -> Self {
        let mut params = CertificateParams::new([]).expect("valid");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().expect("a key");
        let pem = params.self_signed(&key).expect("signs").pem();
        let issuer = Issuer::new(params, key);
        Self { pem, issuer }
    }

    /// What a server on `localhost` needs to show a certificate of this authority.
    fn acceptor(&self) -> TlsAcceptor {
        let key = KeyPair::generate().expect("a key");
        let certificate = CertificateParams::new(["localhost".to_owned()])
            .and_then(|params| params.signed_by(&key, &self.issuer))
            .expect("signs");
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = TlsConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("known versions")
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone()], key)
            .expect("a usable certificate");
        TlsAcceptor::from(Arc::new(config))
    }
}

fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port");
    listener.set_nonblocking(true).expect("can be async");
    let port = listener.local_addr().expect("bound").port();
    (listener, format!("https://localhost:{port}"))
}

/// Ends TLS and passes everything on to `server`. Counts the clients that trusted it.
fn proxy(listener: TcpListener, acceptor: TlsAcceptor, server: String) -> Arc<AtomicUsize> {
    let trusted = Arc::new(AtomicUsize::new(0));
    let count = trusted.clone();
    let listener = tokio::net::TcpListener::from_std(listener).expect("async");
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let (acceptor, server, count) = (acceptor.clone(), server.clone(), count.clone());
            tokio::spawn(async move {
                let Ok(mut client) = acceptor.accept(client).await else {
                    return;
                };
                count.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut server) = tokio::net::TcpStream::connect(server).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                }
            });
        }
    });
    trusted
}

#[test]
fn a_deployment_works_over_https_and_an_unknown_certificate_is_refused() {
    let (known, unknown) = (Authority::new(), Authority::new());
    let file = std::env::temp_dir().join(format!("vibe-https-{}.pem", std::process::id()));
    std::fs::write(&file, &known.pem).expect("writes");
    // SAFETY: the only test of this program, before it starts a thread of its own.
    unsafe { std::env::set_var("SSL_CERT_FILE", &file) };

    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    runtime.block_on(async {
        let (public, address) = listener();
        let server = TestServer::with_env(&[("PUBLIC_WEB_URL", &address)]);
        let behind = server.config().server_url;
        let behind = format!("127.0.0.1:{}", behind.port().expect("a port"));
        let client = |address: &str| {
            // As with only VIBE_WEB_URL set.
            RoomClient::new(ServerConfig::new(Some(address), None).expect("valid"))
        };

        let trusted = proxy(public, known.acceptor(), behind.clone());
        let (alice, bob) = (client(&address), client(&address));
        alice.create("Alice").await.expect("creates");
        let room = alice.room().expect("in a room").id.clone();
        bob.join(&room, "Bob").await.expect("joins");
        bob.send_chat("hello").await.expect("sends");
        eventually("Alice reads it", || alice.chat().len() == 1).await;
        assert_eq!(trusted.load(Ordering::SeqCst), 2);

        let (public, address) = listener();
        let trusted = proxy(public, unknown.acceptor(), behind);
        let mallory = client(&address);
        mallory.create("Mallory").await.expect_err("not trusted");
        assert_ne!(mallory.status(), ConnectionStatus::Connected);
        assert_eq!(trusted.load(Ordering::SeqCst), 0);
    });
    let _ = std::fs::remove_file(&file);
}
