//! The cases of `packages/webrtc/test/snap.test.ts`.

use super::*;
use futures_util::FutureExt;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use tokio::sync::Semaphore;

/// One end of a channel in memory.
#[derive(Default)]
struct Pipe {
    is_open: AtomicBool,
    waiting: AtomicU64,
    /// Whether what is sent waits instead of leaving.
    is_slow: AtomicBool,
    sent: Mutex<Vec<(Vec<u8>, bool)>>,
    to: Mutex<Option<mpsc::UnboundedSender<Event>>>,
}

impl Pipe {
    fn texts(&self) -> Vec<String> {
        let sent = self.sent.lock();
        let texts = sent.iter().filter(|(_, binary)| !binary);
        texts
            .map(|(text, _)| String::from_utf8(text.clone()).unwrap())
            .collect()
    }

    /// The other end hears nothing more.
    fn leads_nowhere(&self) {
        *self.to.lock() = None;
    }

    fn parts(&self) -> Vec<usize> {
        let sent = self.sent.lock();
        let parts = sent.iter().filter(|(_, binary)| *binary);
        parts.map(|(bytes, _)| bytes.len()).collect()
    }
}

impl Wire for Pipe {
    fn is_open(&self) -> bool {
        self.is_open.load(Ordering::SeqCst)
    }

    fn send(&self, data: &[u8], binary: bool) -> bool {
        if !self.is_open() {
            return false;
        }
        self.sent.lock().push((data.to_vec(), binary));
        if self.is_slow.load(Ordering::SeqCst) {
            self.waiting.fetch_add(data.len() as u64, Ordering::SeqCst);
        }
        if let Some(to) = &*self.to.lock() {
            let _ = to.send(if binary {
                Event::Bytes(data.to_vec())
            } else {
                Event::Text(String::from_utf8(data.to_vec()).unwrap())
            });
        }
        true
    }

    fn waiting(&self) -> u64 {
        self.waiting.load(Ordering::SeqCst)
    }

    fn close(&self) {
        self.is_open.store(false, Ordering::SeqCst);
        if let Some(to) = self.to.lock().take() {
            let _ = to.send(Event::Closed);
        }
    }
}

type Shot = Result<Option<Photo>, PhotoFailure>;

/// Somebody whose camera gives the same photo again and again.
struct Sitter {
    allows: AtomicBool,
    shot: Shot,
    /// One permit for each photo that may be finished.
    ready: Arc<Semaphore>,
    begun: AtomicU32,
    told: AtomicU32,
}

impl Sitter {
    fn new(shot: Shot) -> Arc<Self> {
        Arc::new(Self {
            allows: AtomicBool::new(true),
            shot,
            ready: Arc::new(Semaphore::new(1_000)),
            begun: AtomicU32::new(0),
            told: AtomicU32::new(0),
        })
    }

    /// Whose photos are finished only when the test says so.
    fn slow(shot: Shot) -> Arc<Self> {
        Arc::new(Self {
            ready: Arc::new(Semaphore::new(0)),
            ..Arc::into_inner(Self::new(shot)).unwrap()
        })
    }

    fn allow(&self, on: bool) {
        self.allows.store(on, Ordering::SeqCst);
    }

    fn told(&self) -> u32 {
        self.told.load(Ordering::SeqCst)
    }
}

impl Subject for Sitter {
    fn allows(&self) -> bool {
        self.allows.load(Ordering::SeqCst)
    }

    fn take(&self) -> BoxFuture<'static, Shot> {
        self.begun.fetch_add(1, Ordering::SeqCst);
        let (shot, ready) = (self.shot.clone(), self.ready.clone());
        async move {
            ready.acquire().await.unwrap().forget();
            shot
        }
        .boxed()
    }

    fn was_taken(&self) {
        self.told.fetch_add(1, Ordering::SeqCst);
    }
}

fn photo(size: usize) -> Photo {
    let mut jpeg: Vec<u8> = (0..size).map(|i| ((i * 7 + 3) % 251) as u8).collect();
    jpeg[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    Photo {
        jpeg,
        width: 1280,
        height: 720,
    }
}

struct Pair {
    alice: SnapLink,
    bob: SnapLink,
    pipes: [Arc<Pipe>; 2],
}

async fn pair(alice: Arc<Sitter>, bob: Arc<Sitter>) -> Pair {
    let pipes = [Arc::new(Pipe::default()), Arc::new(Pipe::default())];
    let alice = SnapLink::new(pipes[0].clone(), alice);
    let bob = SnapLink::new(pipes[1].clone(), bob);
    *pipes[0].to.lock() = Some(bob.events.clone());
    *pipes[1].to.lock() = Some(alice.events.clone());
    for (pipe, link) in pipes.iter().zip([&alice, &bob]) {
        pipe.is_open.store(true, Ordering::SeqCst);
        let _ = link.events.send(Event::Opened);
    }
    settle().await;
    Pair { alice, bob, pipes }
}

/// Everybody has done everything that needs no waiting.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

fn ask(link: &SnapLink) -> oneshot::Receiver<Answer> {
    let (tx, rx) = oneshot::channel();
    link.ask(tx);
    rx
}

/// The id in the last request that went over this pipe.
fn last_id(pipe: &Pipe) -> String {
    match parse(pipe.texts().last().unwrap()) {
        Some(Message::Snap { id }) => id,
        other => panic!("{other:?} is no request"),
    }
}

#[tokio::test(start_paused = true)]
async fn each_side_learns_what_the_other_allows() {
    let bob = Sitter::new(Ok(Some(photo(1_000))));
    let pair = pair(Sitter::new(Ok(None)), bob.clone()).await;
    assert!(pair.alice.is_available() && pair.bob.is_available());
    bob.allow(false);
    pair.bob.hello();
    settle().await;
    assert!(!pair.alice.is_available());
    assert_eq!(
        ask(&pair.alice).await.unwrap(),
        Err(PhotoFailure::NotAllowed)
    );
    bob.allow(true);
    pair.bob.hello();
    settle().await;
    assert!(pair.alice.is_available());
}

#[tokio::test(start_paused = true)]
async fn a_photo_arrives_byte_for_byte() {
    let shot = photo(5 * CHUNK + 123);
    let (alice, bob) = (Sitter::new(Ok(None)), Sitter::new(Ok(Some(shot.clone()))));
    let pair = pair(alice.clone(), bob.clone()).await;
    assert_eq!(ask(&pair.alice).await.unwrap(), Ok(shot));
    assert_eq!((alice.told(), bob.told()), (0, 1));
    // In parts that every browser takes, after an announcement and before an end.
    assert_eq!(pair.pipes[1].parts(), [vec![CHUNK; 5], vec![123]].concat());
    let texts = pair.pipes[1].texts();
    assert!(matches!(parse(&texts[1]), Some(Message::Photo { .. })));
    assert!(matches!(parse(&texts[2]), Some(Message::End { .. })));
    // As the browser writes it.
    assert_eq!(texts[0], r#"{"t":"hello","v":1,"photos":true}"#);
    assert!(texts[1].contains(r#""type":"image/jpeg""#), "{}", texts[1]);
}

#[tokio::test(start_paused = true)]
async fn it_says_why_there_is_no_photo() {
    for (shot, failure) in [
        (Ok(None), PhotoFailure::CameraOff),
        (Err(PhotoFailure::Failed), PhotoFailure::Failed),
        (Ok(Some(photo(MAX_BYTES + 1))), PhotoFailure::Failed),
    ] {
        let bob = Sitter::new(shot);
        let pair = pair(Sitter::new(Ok(None)), bob.clone()).await;
        assert_eq!(ask(&pair.alice).await.unwrap(), Err(failure));
        assert_eq!(bob.told(), 0);
    }
    // Turned off after the hello, and even while the camera is read: the choice wins.
    let bob = Sitter::slow(Ok(Some(photo(1_000))));
    let pair = pair(Sitter::new(Ok(None)), bob.clone()).await;
    let asked = ask(&pair.alice);
    settle().await;
    bob.allow(false);
    bob.ready.add_permits(1);
    assert_eq!(asked.await.unwrap(), Err(PhotoFailure::NotAllowed));
    let asked = ask(&pair.alice).await.unwrap();
    assert_eq!(asked, Err(PhotoFailure::NotAllowed));
    assert_eq!((bob.told(), bob.begun.load(Ordering::SeqCst)), (0, 1));
    assert!(pair.pipes[1].parts().is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_photo_at_a_time_and_not_too_often() {
    let bob = Sitter::slow(Ok(Some(photo(2_000))));
    let pair = pair(Sitter::new(Ok(None)), bob.clone()).await;
    let first = ask(&pair.alice);
    assert_eq!(ask(&pair.alice).await.unwrap(), Err(PhotoFailure::Failed));
    bob.ready.add_permits(1);
    assert!(first.await.unwrap().is_ok());
    assert_eq!(ask(&pair.alice).await.unwrap(), Err(PhotoFailure::Failed));
    tokio::time::sleep(SPACING).await;
    bob.ready.add_permits(1);
    assert!(ask(&pair.alice).await.unwrap().is_ok());
    assert_eq!(bob.begun.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn a_request_ends_when_nothing_comes_or_the_connection_does() {
    let pair = pair(Sitter::new(Ok(None)), Sitter::new(Ok(None))).await;
    pair.pipes[0].leads_nowhere();
    let begun = Instant::now();
    assert_eq!(ask(&pair.alice).await.unwrap(), Err(PhotoFailure::Failed));
    assert!(begun.elapsed() >= PATIENCE);

    // In the middle of a photo.
    let half = ask(&pair.alice);
    settle().await;
    let id = last_id(&pair.pipes[0]);
    let heading = format!(
        r#"{{"t":"photo","id":"{id}","size":9000,"width":4,"height":4,"type":"image/jpeg"}}"#
    );
    let _ = pair.alice.events.send(Event::Text(heading));
    let _ = pair.alice.events.send(Event::Bytes(photo(100).jpeg));
    settle().await;
    pair.pipes[1].close();
    assert_eq!(half.await.unwrap(), Err(PhotoFailure::Failed));
    assert!(!pair.alice.is_available());
    assert_eq!(
        ask(&pair.alice).await.unwrap(),
        Err(PhotoFailure::Unavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn what_nobody_asked_for_and_what_is_broken_is_dropped() {
    let pair = pair(Sitter::new(Ok(None)), Sitter::new(Ok(None))).await;
    pair.pipes[0].leads_nowhere(); // The test answers instead of Bob.
    let hear = |text: String| {
        let _ = pair.alice.events.send(Event::Text(text));
    };
    let get = |bytes: &[u8]| {
        let _ = pair.alice.events.send(Event::Bytes(bytes.to_vec()));
    };
    let heading = |id: &str, size: usize| {
        format!(
            r#"{{"t":"photo","id":"{id}","size":{size},"width":2,"height":2,"type":"image/jpeg"}}"#
        )
    };
    let end = |id: &str| format!(r#"{{"t":"end","id":"{id}"}}"#);
    let start = [0xff, 0xd8, 0xff];
    hear(heading("nope", 3));
    get(&start);
    hear(end("nope"));

    // More than announced, less than announced, announced twice, and no JPEG at all.
    let broken: [&dyn Fn(&str); 4] = [
        &|id| {
            hear(heading(id, 4));
            get(&[0xff, 0xd8, 0xff, 0, 1]);
        },
        &|id| {
            hear(heading(id, 4));
            get(&start);
            hear(end(id));
        },
        &|id| {
            hear(heading(id, 3));
            hear(heading(id, 3));
            get(&start);
            hear(end(id));
        },
        &|id| {
            hear(heading(id, 3));
            get(b"<h1");
            hear(end(id));
        },
    ];
    for answer in broken {
        let asked = ask(&pair.alice);
        settle().await;
        answer(&last_id(&pair.pipes[0]));
        assert_eq!(asked.await.unwrap(), Err(PhotoFailure::Failed));
    }
    let asked = ask(&pair.alice);
    settle().await;
    let id = last_id(&pair.pipes[0]);
    hear(heading(&id, 4));
    get(&start);
    get(&[7]);
    hear(end(&id));
    assert_eq!(asked.await.unwrap().unwrap().jpeg, [0xff, 0xd8, 0xff, 7]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_connection_never_holds_more_than_a_little() {
    let shot = photo(3 * 1024 * 1024);
    let pair = pair(Sitter::new(Ok(None)), Sitter::new(Ok(Some(shot.clone())))).await;
    let pipe = &pair.pipes[1];
    pipe.is_slow.store(true, Ordering::SeqCst);
    let asked = ask(&pair.alice);
    settle().await;
    let most = HIGH_WATER + 2 * CHUNK as u64;
    let sent = pipe.parts().len();
    assert!((HIGH_WATER..most).contains(&pipe.waiting()), "{sent} parts");
    // A little room is not enough to go on.
    pipe.waiting.store(HIGH_WATER - 1, Ordering::SeqCst);
    let _ = pair.bob.events.send(Event::Sent);
    settle().await;
    assert_eq!(pipe.parts().len(), sent);
    for _ in 0..3 {
        pipe.waiting.store(LOW_WATER, Ordering::SeqCst);
        let _ = pair.bob.events.send(Event::Sent);
        settle().await;
        assert!(pipe.waiting() < most);
    }
    assert_eq!(asked.await.unwrap(), Ok(shot));
}

#[test]
fn every_message_is_checked() {
    let photo = |change: &str, to: &str| {
        let text =
            r#"{"t":"photo","id":"x","size":10,"width":640,"height":480,"type":"image/jpeg"}"#;
        assert!(parse(text).is_some());
        parse(&text.replace(change, to))
    };
    assert_eq!(photo("image/jpeg", "text/html"), None);
    assert_eq!(photo("10", &(MAX_BYTES + 1).to_string()), None);
    assert_eq!(photo("640", "0"), None);
    assert_eq!(photo("640", "8193"), None);
    assert_eq!(photo("480", "1.5"), None);
    for wrong in [
        "not json",
        r#"{"t":"snap","id":"a b"}"#,
        r#"{"t":"snap","id":""}"#,
        r#"{"t":"hello","v":1,"photos":"yes"}"#,
        r#"{"t":"decline","id":"x","reason":"nah"}"#,
        r#"{"t":"else"}"#,
    ] {
        assert_eq!(parse(wrong), None, "{wrong}");
    }
    // Something new in a message does no harm.
    assert!(parse(r#"{"t":"hello","v":2,"photos":true,"looks":3}"#).is_some());
}
