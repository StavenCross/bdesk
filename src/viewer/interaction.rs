use super::*;
#[derive(PartialEq)]
pub(super) enum FrameAction {
    Draw,
    PanelChanged,
    Toggle,
    Close,
}
#[derive(PartialEq, Debug)]
pub(super) enum Intent {
    Claim,
    Menu,
    Forward,
    Ignore,
}
pub(super) fn hit(mine: bool, stopped: bool, content: bool, button: u8) -> Intent {
    match (mine, stopped, content, button) {
        (_, true, _, 3) | (_, _, false, 3) | (false, _, _, 3) => Intent::Menu,
        (false, false, true, 1) => Intent::Claim,
        (true, false, true, _) => Intent::Forward,
        _ => Intent::Ignore,
    }
}
impl Ui {
    // The service authorizes return only while the original checkout is live.
    // Standalone setup and stopped sessions have no eligible prior operator.
    pub(super) fn idle(&mut self, status: &Value, now: Instant, timeout: Duration) -> Option<u64> {
        if !self.ready
            || !self.active
            || self.paused
            || self.menu.is_some()
            || self.drag.is_some()
            || status["mine"] != true
            || status["returnable"] != true
            || status["held"] != 0
            || !status["in_flight"].is_null()
        {
            self.activity = None;
            return None;
        }
        let elapsed = now.duration_since(*self.activity.get_or_insert(now));
        Some(timeout.as_secs().saturating_sub(elapsed.as_secs()))
    }
    pub(super) fn events(
        &mut self,
        win: &mut Window,
        layout: &Layout,
        src: &mut Client,
        status: &mut Value,
        panel: &mut personal::Panel,
    ) -> Any<FrameAction> {
        let mut input = vec![];

        let mut cut = false;
        while let Some(e) = win.x.poll_for_event()? {
            if matches!(
                e,
                Event::KeyPress(_)
                    | Event::KeyRelease(_)
                    | Event::ButtonPress(_)
                    | Event::ButtonRelease(_)
                    | Event::MotionNotify(_)
                    | Event::FocusOut(_)
            ) {
                self.activity = Some(Instant::now());
            }
            let mine = status["mine"] == true;
            let stopped = status["control"]["owner"] == "stopped";
            let control = mine && self.ready && self.active && !self.paused;
            let mut cmd = None;
            match e {
                Event::ClientMessage(e) if e.type_ == win.repainted => self.repainting = false,
                Event::ClientMessage(e)
                    if e.type_ == win.protocols && e.data.as_data32()[0] == win.delete =>
                {
                    if mine {
                        self.command(Command::Back, win, src, status, panel)?;
                    }
                    return Ok(FrameAction::Close);
                }
                Event::DestroyNotify(_) => return Ok(FrameAction::Close),
                Event::ConfigureNotify(e) => {
                    let size = (e.width as usize, e.height as usize);
                    if size.0 > 8192 || size.1 > 4320 || size.0 < 128 || size.1 < 100 {
                        return Err("size".into());
                    }
                    win.restore_anchor(&e)?;
                    win.changed = Some(Instant::now());
                    if size != (win.width, win.height) {
                        (win.width, win.height) = size;
                        self.menu = None;
                        self.ready = false;
                        if mine {
                            cmd = Some(Command::Stop)
                        }
                    }
                }
                Event::FocusIn(_) => self.active = true,
                Event::FocusOut(_) => {
                    self.active = false;
                    self.menu = None;
                    if mine {
                        cmd = Some(Command::Back)
                    }
                }
                Event::MotionNotify(_) if self.repainting => {}
                Event::ButtonPress(e)
                    if self.repainting && e.event_y >= layout.bar as i16 && self.menu.is_none() => {
                }
                Event::MotionNotify(e) => {
                    if let Some(offset) = self.drag {
                        win.drag(offset, e.root_x, e.root_y)?;
                    } else if let Some(menu) = self.menu.as_mut() {
                        menu.hot = menu.at(e.event_x, e.event_y)
                    } else if control && let Some((x, y)) = layout.point(e.event_x, e.event_y) {
                        if matches!(input.last(), Some(Input::Move(..))) {
                            input.pop();
                        }
                        input.push(Input::Move(x, y))
                    }
                }
                Event::ButtonPress(e) => {
                    let (x, y) = (e.event_x, e.event_y);
                    let point = layout.point(x, y);
                    if let Some(menu) = self.menu.take() {
                        if e.detail == 1 {
                            cmd = menu.at(x, y)
                        }
                    } else if win.mini
                        && e.detail == 1
                        && let Some(offset) = win.grip(x, y)
                    {
                        self.drag = Some(offset);
                    } else if (win.width, win.height) == (layout.width, layout.height) {
                        let header = y >= 0 && (y as usize) < layout.bar;
                        let right = win.width.saturating_sub(x as usize);
                        let intent = hit(mine, stopped, point.is_some(), e.detail);
                        let button = e.detail == 1 && layout.can_expand() && (9..43).contains(&y);
                        if header
                            && right < 42
                            && e.detail == 1
                            && (win.mini || layout.can_expand())
                        {
                            if win.mini {
                                self.expanded = true;
                                return Ok(FrameAction::Toggle);
                            }
                            cmd = Some(Command::Panel);
                        } else if layout.panel && !header && right <= PANEL && e.detail == 1 {
                            cmd = layout.center_action(x, y, mine, stopped, self.paused);
                            if cmd == Some(Command::Take)
                                && (!self.active
                                    || src.image.is_empty()
                                    || status["control"]["owner"] == "human")
                            {
                                cmd = None;
                            }
                        } else if button && (93..=222).contains(&right) {
                            if mine {
                                cmd = Some(Command::Back)
                            } else if self.active
                                && !stopped
                                && !self.paused
                                && !src.image.is_empty()
                                && status["control"]["owner"] != "human"
                            {
                                cmd = Some(Command::Take)
                            }
                        } else if intent == Intent::Menu || (header && right < 42 && e.detail == 1)
                        {
                            let anchor = if header && right < 42 {
                                (win.width, layout.bar)
                            } else {
                                (x as usize, y as usize)
                            };
                            self.menu = Some(Menu::new(anchor, layout, mine, stopped, self.paused));
                        } else if e.detail == 1 && (win.mini || header && right < 88) {
                            cmd = Some(Command::Toggle)
                        } else if intent == Intent::Claim
                            && self.active
                            && !self.paused
                            && !src.image.is_empty()
                        {
                            cmd = Some(Command::Take)
                        } else if intent == Intent::Forward
                            && control
                            && let Some((px, py)) = point
                            && e.detail <= 7
                        {
                            input.push(Input::Move(px, py));
                            input.push(Input::Button(e.detail, true))
                        }
                    }
                }
                Event::ButtonRelease(e) if e.detail == 1 && self.drag.is_some() => {
                    self.drag = None;
                    // Expansion in another process can hide us before ConfigureNotify.
                    let actual = win.x.get_geometry(win.id)?.reply()?;
                    (win.width, win.height) = (actual.width.into(), actual.height.into());
                    win.changed = Some(Instant::now());
                    win.remember(true);
                }
                Event::ButtonRelease(e) if control && e.detail <= 7 => {
                    input.push(Input::Button(e.detail, false))
                }

                Event::KeyPress(e) if control => {
                    let shortcut = win.shortcut(&e);
                    if self.menu.is_some() {
                        self.menu = None;
                    } else if let Some(key @ (b'c' | b'x')) = shortcut {
                        cut = key == b'x';
                        input.push(Input::Copy(e.detail));
                        break;
                    } else if shortcut == Some(b'v') {
                        let before = src.request(Request::PasteTarget);
                        if let Ok(target) = serde_json::from_value(before["target"].clone())
                            && let Some(text) = crate::workspace::view::paste::read(win.id)
                        {
                            input.push(Input::Paste(e.detail, target, text));
                            break;
                        } else {
                            self.transfer = Some(if before["target"].is_null() {
                                "Focus a private field first."
                            } else {
                                PASTE_HELP
                            });
                        }
                    } else {
                        input.push(Input::Key(e.detail, true))
                    }
                }
                Event::KeyRelease(e) if control => input.push(Input::Key(e.detail, false)),
                Event::Error(_) => return Err("display error".into()),
                _ => {}
            }
            if input.len() > 60 {
                cmd = Some(Command::Stop)
            }
            if let Some(c) = cmd {
                // Settle queued desktop input before changing the overlay hit area.
                if c == Command::Panel {
                    if !input.is_empty() {
                        *status = src.request(Request::Input(std::mem::take(&mut input)));
                    }
                    self.command(c, win, src, status, panel)?;
                    return Ok(FrameAction::PanelChanged);
                }
                // Independent controls leave the private seat active. Keep its key releases.
                if !matches!(
                    c,
                    Command::PersonalStop | Command::PersonalBack | Command::Corner
                ) {
                    input.clear();
                }

                if self.command(c, win, src, status, panel)? {
                    return Ok(FrameAction::Toggle);
                }
            }
        }
        if !input.is_empty() {
            let copying = matches!(input.last(), Some(Input::Copy(_)));
            let pasting = matches!(input.last(), Some(Input::Paste(..)));
            *status = src.request(Request::Input(input));
            if copying {
                let ok = match status.get_mut("copy").map(Value::take) {
                    Some(Value::String(text)) => {
                        crate::workspace::view::paste::publish(win.id, text)
                    }
                    _ => false,
                };
                self.transfer = (!ok).then_some(if cut {
                    "Cut may have run. Check the app."
                } else {
                    "Copy failed. Use text up to 128 KiB."
                });
            } else if pasting {
                self.transfer = (status["paste_cancelled"] == true)
                    .then_some("Paste canceled. Refocus and retry Ctrl+V.");
            }
        }

        Ok(FrameAction::Draw)
    }
}

#[cfg(test)]
mod tests;
