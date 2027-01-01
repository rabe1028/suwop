//! Generated pixels only. The requests are those that the app builds for a small image.
use super::*;
use suwop_core::app::{Model, Suwop};

pub(super) async fn read_before_deletion(
    ctx: &Context,
    session: &Session,
    id: &str,
    directory: &Path,
) -> Result<Vec<u8>, String> {
    let session = as_in_the_app(ctx, session).await?;
    for _ in 0..80 {
        let (status, bytes) = read(ctx, &session, id, directory).await?;
        if status == 200 && !bytes.is_empty() {
            return Ok(bytes);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("the server did not render the small image before the deletion".into())
}

pub(super) async fn assert_shown(
    ctx: &Context,
    session: &Session,
    (model, keys): (&Model, &[AssetKey]),
    expected: &[u8],
    directory: &Path,
) -> Result<(), String> {
    let mut on_timeline = vec![];
    for key in keys {
        let asset: Value = session
            .json(ctx, &format!("assets/{}", key.asset_id), "GET", None)
            .await?;
        assert_eq!(asset["isTrashed"], true);
        if asset["visibility"] == "timeline" {
            on_timeline.push(key.clone());
        }
    }
    let shown = allowed(model, keys)?;
    assert_eq!(shown, on_timeline);
    assert_eq!(shown.first(), keys.first());
    assert_eq!(ordinary(model, keys)?, []);

    let app = as_in_the_app(ctx, session).await?;
    for key in &shown {
        let (status, bytes) = read(ctx, &app, &key.asset_id, directory).await?;
        assert_eq!(
            status,
            200,
            "Immich {} withholds the image of a photo in the trash",
            session.version.description()
        );
        assert_ne!(bytes.first(), None);
        if Some(key) == keys.first() {
            assert_eq!(bytes, expected);
        }
    }
    Ok(())
}

pub(super) fn assert_withheld(model: &Model, keys: &[AssetKey]) -> Result<(), String> {
    assert_eq!(allowed(model, keys)?, []);
    Ok(())
}

fn allowed(model: &Model, keys: &[AssetKey]) -> Result<Vec<AssetKey>, String> {
    Suwop::trash_content_membership(model, keys)
        .map(|(keys, _)| keys)
        .ok_or_else(|| "no membership of the trash".into())
}

fn ordinary(model: &Model, keys: &[AssetKey]) -> Result<Vec<AssetKey>, String> {
    Suwop::ordinary_content_membership(model, keys)
        .map(|(keys, _)| keys)
        .ok_or_else(|| "no membership of the library".into())
}

async fn as_in_the_app(ctx: &Context, session: &Session) -> Result<Session, String> {
    let app = Session::from_credentials(
        &session.endpoint,
        &session.key,
        true,
        session.version.clone(),
    )?;
    let account: Value = app.json(ctx, "users/me", "GET", None).await?;
    assert_eq!(account["id"], *session.user_id);
    Ok(app)
}

async fn read(
    ctx: &Context,
    session: &Session,
    id: &str,
    directory: &Path,
) -> Result<(u16, Vec<u8>), String> {
    let path = directory.join("trash-thumbnail");
    let mut request = session.preview_request(id, false)?;
    request.download_path = Some(path.to_string_lossy().into_owned());
    let response: HttpResponse = suwop_core::app::io(ctx, ShellOperation::Http(request)).await?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok((response.status, bytes))
}
