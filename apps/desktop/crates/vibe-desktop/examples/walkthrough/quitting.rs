//! Quitting in the middle of it. The last chapter, because the app ends with it.

use crate::walk::Walk;

pub async fn run(walk: &mut Walk<'_>) -> anyhow::Result<()> {
    let friend = &walk.friend();
    walk.start_a_room().await?;
    walk.is_joined_by(friend, "Sarah").await?;
    walk.click("share-screen").await?;
    walk.click("share-window").await?;
    walk.shows("stop-sharing").await?;
    walk.press("secondary-q").await?;
    walk.shows("confirm-leave").await?;
    walk.done("quit while sharing").await?;
    // The app ends by itself now. When it does, the room must know.
    let client = friend.client.clone();
    walk.cx.update(|cx| {
        cx.on_app_quit(move |_| {
            let told = client
                .room()
                .is_some_and(|room| room.participants.len() == 1 && room.screen.live().is_none());
            if told {
                println!("walkthrough passed");
            } else {
                eprintln!("walkthrough failed: the app ended without telling the room");
                std::process::exit(1);
            }
            std::future::ready(())
        })
        .detach();
    });
    walk.click("confirm-leave").await?;
    walk.pause(8_000).await;
    anyhow::bail!("the app did not quit")
}
