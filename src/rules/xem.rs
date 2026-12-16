//! User-triggered scene preview. Only the TVDB series id goes to the provider.
//! No responses are applied until the exact linked episode is confirmed.
use super::*;
use iced::{Task, widget::column};
use serde_json::Value;
use std::{collections::BTreeSet, time::Duration};

const BASE: &str = "https://thexem.info";
type Number = (u32, u32);

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct Target {
    show: u64,
    episode: u64,
    tvdb: u64,
    number: Number,
    epoch: u64,
    request: u64,
}
#[derive(Default)]
pub struct Xem {
    request: u64,
    target: Option<Target>,
    preview: Option<Outcome<Suggestion>>,
    chosen: Option<String>,
}
#[derive(Clone)]
pub enum XemEvent {
    Lookup,
    Ready(Target, Outcome<Suggestion>),
    Choose(String),
    Apply,
    Close,
}
#[derive(Clone, Debug)]
pub struct Suggestion {
    code: String,
    aliases: Vec<String>,
}

fn numbers(v: &Value) -> Option<Number> {
    let season = u32::try_from(v["season"].as_u64()?).ok()?;
    let episode = u32::try_from(v["episode"].as_u64()?).ok()?;
    (episode != 0).then_some((season, episode))
}

fn unique_mapping(rows: &[Value], number: Number) -> Outcome<Number> {
    let mut rows_for_number = rows.iter().filter(|v| numbers(&v["tvdb"]) == Some(number));
    let row = rows_for_number
        .next()
        .ok_or("TheXEM has no mapping for this episode.")?;
    let scene = numbers(&row["scene"]).ok_or("No scene number available.")?;
    if rows_for_number.next().is_some()
        || rows
            .iter()
            .filter(|v| numbers(&v["scene"]) == Some(scene))
            .count()
            != 1
        || !row["scene_2"].is_null()
        || !row["tvdb_2"].is_null()
    {
        return Err("Ambiguous scene mapping. Enter an override manually.".into());
    }
    Ok(scene)
}

// A show-wide alias must never come from a season-specific name.
fn names(data: &Value) -> Vec<String> {
    let Some(all) = data["all"].as_object() else {
        return vec![];
    };
    all.values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= 90 && !v.chars().any(char::is_control))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(30)
        .map(str::to_owned)
        .collect()
}

async fn fetch(client: &reqwest::Client, base: &str, path: &str, tvdb: u64) -> Outcome<Value> {
    let mut res = client
        .get(format!("{base}/map/{path}"))
        .query(&[("origin", "tvdb"), ("id", tvdb.to_string().as_str())])
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| "Cannot reach TheXEM.")?;
    if !res.status().is_success() {
        return Err(format!("TheXEM returned HTTP {}.", res.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| "TheXEM response interrupted.")?
    {
        if body.len() + chunk.len() > 4_000_000 {
            return Err("Mapping exceeds the size limit.".into());
        }
        body.extend_from_slice(&chunk);
    }
    let mut value: Value = serde_json::from_slice(&body).map_err(|_| "Invalid TheXEM response.")?;
    if value["result"] != "success" {
        return Err("TheXEM has no mapping for this show.".into());
    }
    Ok(value["data"].take())
}
async fn lookup(base: &str, target: Target) -> Outcome<Suggestion> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("TVTime/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Cannot initialize TheXEM lookup.")?;
    let data = fetch(&client, base, "all", target.tvdb).await?;
    let (s, e) = unique_mapping(
        data.as_array().ok_or("Unexpected TheXEM data.")?,
        target.number,
    )?;
    let aliases = fetch(&client, base, "names", target.tvdb)
        .await
        .map(|v| names(&v))
        .unwrap_or_default();
    Ok(Suggestion {
        code: format!("S{s:02}E{e:02}"),
        aliases,
    })
}

fn event(e: XemEvent) -> Msg {
    msg(Event::Xem(e))
}
impl App {
    fn xem_target(&self) -> Option<Target> {
        let svc = &self.services;
        let (show, episode) = svc.target?;
        let tvdb = *self.library.tvdb.get(&show)?;
        if tvdb == 0 || tvdb >= crate::migration::TRAKT_BASE {
            return None;
        }
        let series = self.library.show(show)?;
        let ep = series.episodes.iter().find(|e| e.id == episode)?;
        let number = (ep.season, ep.number?);
        if series
            .episodes
            .iter()
            .any(|e| e.id != episode && ep.season == e.season && ep.number == e.number)
        {
            return None;
        }
        Some(Target {
            show,
            episode,
            tvdb,
            number,
            epoch: svc.search_epoch,
            request: svc.xem.request,
        })
    }
    pub fn xem_event(&mut self, e: XemEvent) -> Task<Msg> {
        let Some(mut target) = self.xem_target() else {
            return Task::none();
        };
        let state = &mut self.services.xem;
        match e {
            XemEvent::Lookup => {
                // A close and reopen need a distinct id within the same search epoch.
                target.request += 1;
                *state = Xem {
                    target: Some(target),
                    request: target.request,
                    ..Default::default()
                };
                return Task::perform(lookup(BASE, target), move |v| {
                    event(XemEvent::Ready(target, v))
                });
            }
            XemEvent::Close => {
                *state = Xem {
                    request: state.request,
                    ..Default::default()
                }
            }
            _ if state.target != Some(target) => {}
            XemEvent::Ready(t, v) if t == target && state.preview.is_none() => {
                state.preview = Some(v)
            }
            XemEvent::Ready(_, _) => {}
            XemEvent::Choose(name) => {
                if let Some(Ok(suggestion)) = &state.preview {
                    state.chosen = suggestion.aliases.contains(&name).then_some(name);
                }
            }
            XemEvent::Apply => {
                if let Some(Ok(suggestion)) = state.preview.take() {
                    let alias = state.chosen.take();
                    if let Some(alias) = alias {
                        let _ = self.service(Event::Rule(Edit::Set(target.show, "alias", alias)));
                    }
                    return self.service(Event::Rule(Edit::Code(
                        target.show,
                        target.episode,
                        suggestion.code,
                    )));
                }
            }
        }
        Task::none()
    }

    pub(super) fn xem_view(&self) -> Option<Element<'_, Msg>> {
        let target = self.xem_target()?;
        let p = self.colors();
        let state = &self.services.xem;
        let mut body = column![].spacing(6);
        let link = |label: &'static str, e| {
            button(text(label).size(14))
                .style(button::text)
                .on_press(event(e))
        };
        if state.target != Some(target) {
            return Some(link("Check numbering on TheXEM", XemEvent::Lookup).into());
        }
        let close = link("Close", XemEvent::Close);
        match &state.preview {
            None => {
                body = body.push(row![text("Checking TheXEM…").size(14), close].align_y(Center))
            }
            Some(Err(reason)) => {
                body = body.push(row![text(reason).size(14).width(Fill), close].align_y(Center))
            }
            Some(Ok(found)) => {
                let original = format!("S{:02}E{:02}", target.number.0, target.number.1);
                body = body.push(
                    row![
                        text(format!("TVDB {original}   →   TheXEM {}", found.code))
                            .size(14)
                            .width(Fill),
                        link("Apply correction", XemEvent::Apply),
                        close
                    ]
                    .align_y(Center),
                );
                if !found.aliases.is_empty() {
                    let mut choices = found.aliases.clone();
                    let keep = "Keep current show name".to_string();
                    choices.insert(0, keep.clone());
                    body = body.push(
                        pick_list(choices, Some(state.chosen.clone().unwrap_or(keep)), |s| {
                            event(XemEvent::Choose(s))
                        })
                        .text_size(14)
                        .width(Fill)
                        .padding([8, 12])
                        .style(move |_, _| pick_list::Style {
                            background: p.control.into(),
                            border: iced::border::rounded(14),
                            text_color: p.ink,
                            placeholder_color: p.muted,
                            handle_color: p.muted,
                        }),
                    );
                }
                body=body.push(text("The number affects this episode only. A selected alias changes every search for this show.").size(13).color(p.muted));
            }
        }
        Some(body.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, method, path, query_param},
    };

    #[test]
    fn ambiguous_or_invalid_numbers_cannot_be_applied() {
        let row = json!({"tvdb":{"season":2,"episode":1},"scene":{"season":3,"episode":4}});
        let reverse = json!({"tvdb":{"season":2,"episode":2},"scene":{"season":3,"episode":4}});
        let split = json!({"tvdb":{"season":2,"episode":1},"scene":{"season":3,"episode":4},"scene_2":{"season":3,"episode":5}});
        let invalid = json!({"tvdb":{"season":2,"episode":1},"scene":{"season":0,"episode":0}});
        assert_eq!(
            unique_mapping(std::slice::from_ref(&row), (2, 1)).unwrap(),
            (3, 4)
        );
        assert!(unique_mapping(&[row.clone(), row.clone()], (2, 1)).is_err());
        assert!(unique_mapping(&[row, reverse], (2, 1)).is_err());
        assert!(unique_mapping(&[split], (2, 1)).is_err());
        assert!(unique_mapping(&[invalid], (2, 1)).is_err());
    }

    #[tokio::test]
    async fn preview_requires_confirmation_and_rejects_older_responses() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(crate::Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 33,
            name: "Test".into(),
            episodes: vec![Episode {
                id: 45,
                title: "Second".into(),
                season: 2,
                number: Some(1),
                airs: None,
                special: false,
                marks: Default::default(),
            }],
        });
        let _ = app.service(Event::Link(33, 45));
        assert!(app.xem_target().is_none());
        app.library.tvdb.insert(33, 999);
        let server = MockServer::start().await;
        for (route, data) in [
            (
                "/map/all",
                json!([{"tvdb":{"season":2,"episode":1},"scene":{"season":4,"episode":3}}]),
            ),
            (
                "/map/names",
                json!({"2":{"us":["Wrong season"]},"all":{"jp":["Alternate"],"us":["Alternate"]}}),
            ),
        ] {
            Mock::given(method("GET"))
                .and(path(route))
                .and(query_param("origin", "tvdb"))
                .and(query_param("id", "999"))
                .and(header("accept", "application/json"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"result":"success","data":data})),
                )
                .expect(1)
                .mount(&server)
                .await;
        }
        // Drop the live task and run the same request against a local fixture.
        let _ = app.xem_event(XemEvent::Lookup);
        let stale = app.xem_target().unwrap();
        let suggestion = lookup(&server.uri(), stale).await.unwrap();
        assert_eq!(suggestion.aliases, ["Alternate"]);
        assert_eq!(suggestion.code, "S04E03");
        let _ = app.xem_event(XemEvent::Close);
        let _ = app.xem_event(XemEvent::Lookup);
        let current = app.xem_target().unwrap();
        let _ = app.xem_event(XemEvent::Ready(stale, Ok(suggestion.clone())));
        assert!(app.services.xem.preview.is_none());
        let _ = app.xem_event(XemEvent::Ready(current, Ok(suggestion)));
        let _ = app.xem_event(XemEvent::Choose("Alternate".into()));
        assert_eq!(app.services.term, "Test S02E01");
        drop(app.xem_view());
        let _ = app.xem_event(XemEvent::Apply);
        assert_eq!(app.services.term, "Alternate S04E03");
        assert_eq!(app.library.shows[0].episodes[0].code(), "S02E01");
        assert!(app.services.xem.preview.is_none());
    }

    #[tokio::test]
    #[ignore = "Live TheXEM check with a fixed public TVDB id"]
    async fn live_xem_public_mapping() {
        let suggestion = lookup(
            BASE,
            Target {
                show: 1,
                episode: 1,
                tvdb: 267440,
                number: (1, 1),
                epoch: 0,
                request: 1,
            },
        )
        .await
        .unwrap();
        assert_eq!(suggestion.code, "S01E01");
        assert!(!suggestion.aliases.is_empty());
    }
}
