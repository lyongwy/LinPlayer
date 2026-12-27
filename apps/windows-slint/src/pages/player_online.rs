use super::*;
use crate::online_sub::{self, Hit};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(super) struct Library {
    pub(super) expired: AtomicBool,
    tracks: Mutex<Vec<Entry>>,
    original: Mutex<Option<String>>,
}

pub(super) enum Action {
    Load(Hit),
    Remove(String),
}

struct Entry {
    id: String,
    title: String,
    urls: Vec<String>,
    file: NamedTempFile,
}

impl Entry {
    fn matches(&self, track: &Value) -> bool {
        track["type"] == "sub"
            && track["external"] == true
            && track["id"]
                .as_u64()
                .is_some_and(|id| id.to_string() == self.id)
            && track["external-filename"]
                .as_str()
                .is_some_and(|name| std::path::Path::new(name) == self.file.path())
    }
    fn same_bytes(&self, bytes: &[u8]) -> bool {
        self.file
            .as_file()
            .metadata()
            .is_ok_and(|m| m.len() == bytes.len() as u64)
            && std::fs::read(self.file.path()).is_ok_and(|old| old == bytes)
    }
}

fn tracks(ctx: &AppCtx) -> Result<Vec<Value>, &'static str> {
    let raw = ctx
        .core
        .player_mpv_get(json!({"name":"track-list"}))
        .map_err(|_| "读取字幕轨失败")?;
    serde_json::from_str(raw["value"].as_str().ok_or("未能确认字幕轨")?)
        .map_err(|_| "未能确认字幕轨")
}

impl Library {
    pub(super) fn actions(
        &self,
        hits: &[Hit],
        tracks: &ModelRc<TrackItemData>,
        secondary: &str,
    ) -> Vec<SharedString> {
        // Never wait on file IO or mpv from the UI. Completion refreshes the labels again.
        let entries = self.tracks.try_lock().ok();
        hits.iter()
            .map(|hit| {
                let entry = entries
                    .as_ref()
                    .and_then(|items| items.iter().find(|e| e.urls.contains(&hit.url)));
                let track = entry.and_then(|e| {
                    tracks.iter().find(|t| {
                        t.online_owned && t.id.as_str() == e.id && t.title.as_str() == e.title
                    })
                });
                match track {
                    Some(t) if t.id.as_str() == secondary => "副字幕",
                    Some(t) if t.selected => "主字幕",
                    Some(_) => "已加载",
                    None => hit.action(),
                }
                .into()
            })
            .collect()
    }

    pub(super) fn owns(&self, id: &str, title: &str) -> bool {
        self.tracks
            .lock()
            .unwrap()
            .iter()
            .any(|t| t.id == id && t.title == title)
    }
    pub(super) fn original(&self, ctx: &AppCtx, item: &ActivePlayItem) -> String {
        if item.series_id.is_empty() || item.server.is_empty() || !item.local_path.is_empty() {
            return String::new();
        }
        if let Some(name) = self.original.lock().unwrap().clone() {
            return name;
        }
        let Some(session) = ctx.current_session().filter(|s| s.server == item.server) else {
            return String::new();
        };
        let Ok(v) = ctx
            .core
            .emby_item_detail(session.to_args_with(json!({"item_id":item.series_id})))
        else {
            return String::new();
        };
        let name = str_field(&v, "original_title");
        *self.original.lock().unwrap() = Some(name.clone());
        name
    }
}
impl PlayerController {
    pub(super) fn reset_online(&self) {
        // Invalidate queued callbacks even if a request still holds the old library.
        let old = std::mem::take(&mut *self.online.write().unwrap());
        old.expired.store(true, Ordering::Release);
        if let Ok(mut tracks) = old.tracks.try_lock() {
            tracks.clear();
        }
        if let Some(o) = self.overlay.upgrade() {
            o.set_online_busy(false);
            o.set_online_language(0);
            o.set_online_results(Default::default());
            o.set_online_default("".into());
            o.set_online_query("".into());
            o.set_online_aliases("".into());
            o.set_online_file("".into());
            o.set_online_movie(false);
            o.set_online_message("".into());
        }
    }

    pub(super) fn online_current(&self, library: &Arc<Library>, before: &ActivePlayItem) -> bool {
        if !Arc::ptr_eq(&self.online.read().unwrap(), library) {
            return false;
        }
        let now = self.active_item.read().unwrap();
        before.item_id == now.item_id
            && before.server == now.server
            && before.local_path == now.local_path
    }

    fn manage_online(
        &self,
        ctx: &AppCtx,
        library: &Arc<Library>,
        before: &ActivePlayItem,
        action: Action,
    ) -> Result<&'static str, &'static str> {
        let valid = || {
            if self.online_current(library, before) {
                Ok(())
            } else {
                Err("播放项目已切换")
            }
        };
        valid()?;
        let list = tracks(ctx)?;
        valid()?;
        let mut items = library.tracks.lock().unwrap();
        items.retain(|entry| list.iter().any(|track| entry.matches(track)));
        let hit = match action {
            Action::Remove(id) => {
                let index = items
                    .iter()
                    .position(|t| t.id == id)
                    .ok_or("找不到对应的在线字幕")?;
                valid()?;
                ctx.core
                    .player_mpv_command(json!({"args":["sub-remove",id]}))
                    .map_err(|_| "移除失败，请重试")?;
                items.remove(index);
                return Ok("已移除在线字幕");
            }
            Action::Load(hit) => hit,
        };
        let select = |id: &str| {
            valid()?;
            ctx.core
                .player_set_track(json!({"kind":"sub","id":id}))
                .map_err(|_| "切换字幕失败")?;
            Ok("已切换到已有字幕")
        };
        if let Some(t) = items.iter().find(|t| t.urls.contains(&hit.url)) {
            return select(&t.id);
        }
        drop(items);
        let bytes = online_sub::fetch(&hit).map_err(|e| online_sub::message(&e))?;
        valid()?;
        let mut items = library.tracks.lock().unwrap();
        if let Some(t) = items.iter_mut().find(|t| t.same_bytes(&bytes)) {
            t.urls.push(hit.url);
            return select(&t.id);
        }
        let file = online_sub::save(&bytes, &hit.ext).map_err(|_| "无法保存临时字幕")?;
        let title = format!("{} · {}", hit.label(), hit.name);
        valid()?;
        let result = ctx
            .core
            .player_add_subtitle(json!({"url":file.path(),"title":title,"select":true}))
            .map_err(|_| "加载失败，请先播放视频")?;
        let id = result["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or("未能确认挂载的轨道")?
            .to_string();
        items.push(Entry {
            id,
            title,
            urls: vec![hit.url],
            file,
        });
        Ok("已加载并选中")
    }

    pub(super) fn run_online(self: &Arc<Self>, ctx: AppCtx, action: Action) {
        let Some(ov) = self.overlay.upgrade() else {
            return;
        };
        if ov.get_online_busy() {
            return;
        }
        let removed = match &action {
            Action::Remove(id) => Some(id.clone()),
            Action::Load(_) => None,
        };
        ov.set_online_busy(true);
        ov.set_online_message(
            if removed.is_some() {
                "正在移除…"
            } else {
                "正在加载…"
            }
            .into(),
        );
        let ctrl = self.clone();
        let library = self.online.read().unwrap().clone();
        let before = self.active_item.read().unwrap().clone();
        std::thread::spawn(move || {
            let result = ctrl.manage_online(&ctx, &library, &before, action);
            if !ctrl.online_current(&library, &before) {
                return;
            }
            ctrl.refresh_tracks(&ctx);
            let _ = slint::invoke_from_event_loop(move || {
                if !ctrl.online_current(&library, &before) {
                    return;
                }
                if let Some(o) = ctrl.overlay.upgrade() {
                    if result.is_ok()
                        && removed.as_deref() == Some(o.get_active_secondary_sub().as_str())
                    {
                        o.set_active_secondary_sub("no".into());
                    }
                    o.invoke_refresh_online_actions();
                    o.set_online_message(result.unwrap_or_else(|msg| msg).into());
                    o.set_online_busy(false);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actions_follow_track_selection_aliases_and_removal() {
        let library = Library::default();
        let hits = ["first", "alias", "new"].map(|url| Hit {
            url: url.into(),
            ext: "srt".into(),
            ..Default::default()
        });
        library.tracks.lock().unwrap().push(Entry {
            id: "3".into(),
            title: "sample".into(),
            urls: vec!["first".into(), "alias".into()],
            file: online_sub::save(b"test", "srt").unwrap(),
        });
        let labels = |selected: bool, secondary: &str, owned: bool| {
            let tracks = ModelRc::from(Rc::new(VecModel::from(vec![TrackItemData {
                id: "3".into(),
                title: "sample".into(),
                selected,
                online_owned: owned,
                ..Default::default()
            }])));
            library
                .actions(&hits, &tracks, secondary)
                .into_iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(true, "no", true), ["主字幕", "主字幕", "加载"]);
        assert_eq!(labels(true, "3", true), ["副字幕", "副字幕", "加载"]);
        assert_eq!(labels(false, "no", true), ["已加载", "已加载", "加载"]);
        assert_eq!(labels(true, "no", false), ["加载"; 3]);
        library.tracks.lock().unwrap().clear();
        assert_eq!(labels(true, "no", true), ["加载"; 3]);
    }
    #[test]
    fn online_only_and_cleanup() {
        let file = online_sub::save(b"test", "srt").unwrap();
        let path = file.path().to_owned();
        let entry = Entry {
            id: "2".into(),
            title: "example".into(),
            urls: vec![],
            file,
        };
        let mut row = json!({"type":"sub","id":2,"external":true,"external-filename":path});
        assert!(entry.matches(&row));
        row["id"] = json!(3);
        assert!(!entry.matches(&row));
        row["id"] = json!(2);
        row["external"] = json!(false);
        assert!(!entry.matches(&row));
        row["external"] = json!(true);
        row["external-filename"] = json!("local.srt");
        assert!(!entry.matches(&row));
        assert!(entry.same_bytes(b"test"));
        assert!(!entry.same_bytes(b"text"));
        let library = Library::default();
        library.tracks.lock().unwrap().push(entry);
        assert!(library.owns("2", "example"));
        drop(library);
        assert!(!path.exists());
    }
}
