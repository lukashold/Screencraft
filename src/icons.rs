use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

/// Eigenes Screencraft-Logo-Emblem (abgerundeter Türkis-Rahmen + Sucher + Aufnahme-Punkt).
pub fn draw_brand_emblem(painter: &Painter, center: Pos2, accent: Color32, rec_dot: Color32) {
    let outer = Rect::from_center_size(center, Vec2::splat(20.0));
    painter.rect_filled(outer, CornerRadius::same(5), accent);
    let inner = Rect::from_center_size(center, Vec2::splat(12.0));
    painter.rect_stroke(
        inner,
        CornerRadius::same(2),
        Stroke::new(1.6_f32, Color32::from_rgb(16, 20, 26)),
        StrokeKind::Inside,
    );
    painter.circle_filled(center, 2.7, rec_dot);
}

/// Flaches Monitor-Icon (Rechteck-Rahmen + Standfuß).
pub fn draw_monitor_icon(painter: &Painter, center: Pos2, color: Color32) {
    let screen = Rect::from_center_size(Pos2::new(center.x, center.y - 3.0), Vec2::new(28.0, 19.0));
    painter.rect_stroke(
        screen,
        CornerRadius::same(1),
        Stroke::new(2.2_f32, color),
        StrokeKind::Inside,
    );
    // Hals + Fuß
    let base = vec![
        Pos2::new(center.x - 2.5, screen.bottom() + 0.5),
        Pos2::new(center.x + 2.5, screen.bottom() + 0.5),
        Pos2::new(center.x + 6.5, screen.bottom() + 5.5),
        Pos2::new(center.x - 6.5, screen.bottom() + 5.5),
    ];
    painter.add(Shape::convex_polygon(base, color, Stroke::NONE));
}

/// Dünner Chevron (^ oder v).
pub fn draw_chevron(painter: &Painter, center: Pos2, up: bool, size: f32, color: Color32) {
    let dy = if up { size * 0.5 } else { -size * 0.5 };
    let pts = vec![
        Pos2::new(center.x - size, center.y + dy),
        Pos2::new(center.x, center.y - dy),
        Pos2::new(center.x + size, center.y + dy),
    ];
    painter.add(Shape::line(pts, Stroke::new(1.5_f32, color)));
}

/// Flaches Bandicam-HDMI/Gerät-Icon (Capture-Box + Linse + HDMI-Text).
pub fn draw_hdmi_icon(painter: &Painter, center: Pos2, color: Color32, bg: Color32) {
    let body = Rect::from_center_size(Pos2::new(center.x, center.y - 5.5), Vec2::new(26.0, 12.0));
    painter.rect_filled(body, CornerRadius::same(3), color);
    painter.circle_filled(body.center(), 4.2, bg);
    painter.circle_filled(body.center(), 2.2, color);
    painter.circle_filled(Pos2::new(body.right() - 4.0, body.center().y - 2.0), 1.1, bg);
    painter.text(
        Pos2::new(center.x, center.y + 8.5),
        Align2::CENTER_CENTER,
        "HDMI",
        FontId::proportional(9.5),
        color,
    );
}

/// Flaches Bandicam-Gamepad-Icon (Controller-Silhouette + D-Pad + Buttons).
pub fn draw_gamepad_icon(painter: &Painter, center: Pos2, color: Color32, bg: Color32) {
    // Oberer Körper
    let body = Rect::from_center_size(Pos2::new(center.x, center.y - 1.5), Vec2::new(26.0, 13.0));
    painter.rect_filled(body, CornerRadius::same(6), color);
    // Linker & rechter Griff
    painter.circle_filled(Pos2::new(center.x - 9.5, center.y + 3.5), 5.5, color);
    painter.circle_filled(Pos2::new(center.x + 9.5, center.y + 3.5), 5.5, color);
    // D-Pad links (Ausschnitt in Hintergrundfarbe)
    let dp = Pos2::new(center.x - 7.5, center.y - 1.5);
    painter.rect_filled(
        Rect::from_center_size(dp, Vec2::new(6.5, 2.0)),
        CornerRadius::ZERO,
        bg,
    );
    painter.rect_filled(
        Rect::from_center_size(dp, Vec2::new(2.0, 6.5)),
        CornerRadius::ZERO,
        bg,
    );
    // Zwei Action-Buttons rechts
    painter.circle_filled(Pos2::new(center.x + 6.5, center.y - 3.0), 1.6, bg);
    painter.circle_filled(Pos2::new(center.x + 9.8, center.y - 0.5), 1.6, bg);
}

/// Flaches Bandicam-Webcam-Icon (runde Kamera + Standfuß + optionales ×).
pub fn draw_webcam_icon(
    painter: &Painter,
    center: Pos2,
    color: Color32,
    bg: Color32,
    show_cross: bool,
    cross_color: Color32,
) {
    let head_c = Pos2::new(center.x, center.y - 2.5);
    painter.circle_filled(head_c, 9.0, color);
    painter.circle_filled(head_c, 5.2, bg);
    painter.circle_filled(head_c, 2.5, color);
    // Standfuß
    let stand = vec![
        Pos2::new(center.x - 6.0, head_c.y + 8.5),
        Pos2::new(center.x + 6.0, head_c.y + 8.5),
        Pos2::new(center.x + 9.5, head_c.y + 13.0),
        Pos2::new(center.x - 9.5, head_c.y + 13.0),
    ];
    painter.add(Shape::convex_polygon(stand, color, Stroke::NONE));

    if show_cross {
        let xc = Pos2::new(center.x + 15.0, center.y + 11.0);
        let st = Stroke::new(1.7_f32, cross_color);
        painter.line_segment([Pos2::new(xc.x - 4.0, xc.y - 4.0), Pos2::new(xc.x + 4.0, xc.y + 4.0)], st);
        painter.line_segment([Pos2::new(xc.x + 4.0, xc.y - 4.0), Pos2::new(xc.x - 4.0, xc.y + 4.0)], st);
    }
}

/// Flaches Bandicam-Lautsprecher-Icon (Konus + 2 Schallwellen).
pub fn draw_speaker_icon(painter: &Painter, center: Pos2, color: Color32) {
    let x = center.x - 3.0;
    let y = center.y;
    // Basis-Block
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(x - 4.5, y), Vec2::new(4.5, 7.5)),
        CornerRadius::same(1),
        color,
    );
    // Konus
    let cone = vec![
        Pos2::new(x - 2.5, y - 3.8),
        Pos2::new(x + 3.0, y - 8.0),
        Pos2::new(x + 3.0, y + 8.0),
        Pos2::new(x - 2.5, y + 3.8),
    ];
    painter.add(Shape::convex_polygon(cone, color, Stroke::NONE));

    // Zwei Schallwellen-Bögen
    for (r, width) in [(4.5_f32, 1.5_f32), (8.0_f32, 1.5_f32)] {
        let pts: Vec<Pos2> = (-4..=4)
            .map(|i| {
                let a = (i as f32 / 4.0) * 0.85;
                Pos2::new(x + 3.0 + a.cos() * r, y + a.sin() * r)
            })
            .collect();
        painter.add(Shape::line(pts, Stroke::new(width, color)));
    }
}

/// Flaches Bandicam-Mikrofon-Icon (Kapsel + U-Bügel + Fuß).
pub fn draw_mic_icon(painter: &Painter, center: Pos2, color: Color32) {
    let cap = Rect::from_center_size(Pos2::new(center.x, center.y - 3.5), Vec2::new(7.0, 11.0));
    painter.rect_filled(cap, CornerRadius::same(3), color);
    let st = Stroke::new(1.6_f32, color);
    let r = 6.2_f32;
    let cy = center.y - 1.5;
    let pts: Vec<Pos2> = (0..=10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 10.0);
            Pos2::new(center.x + angle.cos() * r, cy + angle.sin() * r)
        })
        .collect();
    painter.add(Shape::line(pts, st));
    painter.line_segment([Pos2::new(center.x, cy + r), Pos2::new(center.x, cy + r + 3.8)], st);
    painter.line_segment(
        [
            Pos2::new(center.x - 4.5, cy + r + 3.8),
            Pos2::new(center.x + 4.5, cy + r + 3.8),
        ],
        st,
    );
}

/// Flaches Bandicam-Mausklick-Icon (Zeiger + 2 Klick-Ringe).
pub fn draw_mouse_click_icon(painter: &Painter, center: Pos2, color: Color32) {
    let ring_c = Pos2::new(center.x - 2.0, center.y - 2.0);
    let st = Stroke::new(1.4_f32, color);
    // Äußerer & innerer Bogen (oben-links)
    for r in [9.0_f32, 5.2_f32] {
        let pts: Vec<Pos2> = (0..=12)
            .map(|i| {
                let a = 0.8 + (i as f32 / 12.0) * 4.5;
                Pos2::new(ring_c.x + a.cos() * r, ring_c.y + a.sin() * r)
            })
            .collect();
        painter.add(Shape::line(pts, st));
    }
    // Mauszeiger-Pfeil
    let tip = Pos2::new(ring_c.x + 1.0, ring_c.y + 1.0);
    let arrow = vec![
        tip,
        Pos2::new(tip.x + 10.0, tip.y + 7.5),
        Pos2::new(tip.x + 5.5, tip.y + 8.0),
        Pos2::new(tip.x + 2.5, tip.y + 12.0),
    ];
    painter.add(Shape::convex_polygon(arrow, color, Stroke::NONE));
}

/// Klassisches Serif-T für Text-Overlay.
pub fn draw_text_t_icon(painter: &Painter, center: Pos2, color: Color32) {
    let top_y = center.y - 9.0;
    let bot_y = center.y + 9.0;
    // Querbalken oben + Serifen
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(center.x - 8.5, top_y), Pos2::new(center.x + 8.5, top_y + 2.6)),
        CornerRadius::ZERO,
        color,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(center.x - 8.5, top_y), Pos2::new(center.x - 6.3, top_y + 5.0)),
        CornerRadius::ZERO,
        color,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(center.x + 6.3, top_y), Pos2::new(center.x + 8.5, top_y + 5.0)),
        CornerRadius::ZERO,
        color,
    );
    // Vertikaler Stamm
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(center.x - 1.6, top_y), Pos2::new(center.x + 1.6, bot_y)),
        CornerRadius::ZERO,
        color,
    );
    // Fuß-Serife
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(center.x - 4.8, bot_y - 2.2), Pos2::new(center.x + 4.8, bot_y)),
        CornerRadius::ZERO,
        color,
    );
}

/// Zwei scharfe Pause-Balken (||).
pub fn draw_pause_icon(painter: &Painter, center: Pos2, color: Color32) {
    let left = Rect::from_center_size(Pos2::new(center.x - 4.5, center.y), Vec2::new(4.2, 18.0));
    let right = Rect::from_center_size(Pos2::new(center.x + 4.5, center.y), Vec2::new(4.2, 18.0));
    painter.rect_filled(left, CornerRadius::same(1), color);
    painter.rect_filled(right, CornerRadius::same(1), color);
}

/// Flaches Bandicam-Kamera-Icon für Screenshots.
pub fn draw_camera_icon(painter: &Painter, center: Pos2, color: Color32, bg: Color32) {
    let body = Rect::from_center_size(Pos2::new(center.x, center.y + 1.5), Vec2::new(24.0, 15.0));
    painter.rect_filled(body, CornerRadius::same(2), color);
    // Sucher oben mittig
    let hump = vec![
        Pos2::new(center.x - 5.5, body.top() + 0.5),
        Pos2::new(center.x - 3.5, body.top() - 3.5),
        Pos2::new(center.x + 3.5, body.top() - 3.5),
        Pos2::new(center.x + 5.5, body.top() + 0.5),
    ];
    painter.add(Shape::convex_polygon(hump, color, Stroke::NONE));
    // Linse
    painter.circle_filled(body.center(), 4.8, bg);
    painter.circle_filled(body.center(), 2.6, color);
}

/// Vertikaler Bandicam-Pegelbalken (Blau für Lautsprecher, Orange für Mikrofon).
pub fn draw_vertical_vu_meter(ui: &mut egui::Ui, level: f32, warm_orange: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(4.5, 34.0), egui::Sense::hover());
    let segments = 9;
    let gap = 1.5_f32;
    let seg_h = (rect.height() - gap * (segments as f32 - 1.0)) / segments as f32;
    let lit = ((level * segments as f32).ceil() as usize).min(segments);

    let dim_col = if warm_orange {
        Color32::from_rgb(74, 52, 24)
    } else {
        Color32::from_rgb(20, 62, 60)
    };
    let lit_col = if warm_orange {
        Color32::from_rgb(245, 158, 11)
    } else {
        Color32::from_rgb(20, 184, 166)
    };

    for i in 0..segments {
        let y_top = rect.bottom() - (i as f32 + 1.0) * seg_h - i as f32 * gap;
        let seg_rect = Rect::from_min_size(Pos2::new(rect.left(), y_top), Vec2::new(rect.width(), seg_h));
        let col = if i < lit {
            if i == segments - 1 {
                Color32::from_rgb(232, 56, 52)
            } else {
                lit_col
            }
        } else {
            dim_col
        };
        ui.painter().rect_filled(seg_rect, CornerRadius::ZERO, col);
    }
}

/// Scharfer Vektor-Haken (vermeidet fehlende Unicode-Glyphen ☐ in egui-Standardfonts).
pub fn draw_checkmark_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let st = Stroke::new(2.0_f32, color);
    let p1 = Pos2::new(center.x - size * 0.45, center.y + size * 0.02);
    let p2 = Pos2::new(center.x - size * 0.12, center.y + size * 0.38);
    let p3 = Pos2::new(center.x + size * 0.50, center.y - size * 0.36);
    painter.line_segment([p1, p2], st);
    painter.line_segment([p2, p3], st);
}

/// Scharfes Vektor-Kreuz (z. B. für Fehler- oder Aus-Status).
pub fn draw_cross_icon(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let r = size * 0.38;
    let st = Stroke::new(1.8_f32, color);
    painter.line_segment(
        [Pos2::new(center.x - r, center.y - r), Pos2::new(center.x + r, center.y + r)],
        st,
    );
    painter.line_segment(
        [Pos2::new(center.x + r, center.y - r), Pos2::new(center.x - r, center.y + r)],
        st,
    );
}

/// Kleines durchgestrichenes Kreis-Icon für "Ausgeschaltet".
pub fn draw_mute_circle_icon(painter: &Painter, center: Pos2, color: Color32) {
    let r = 5.5_f32;
    let st = Stroke::new(1.5_f32, color);
    painter.circle_stroke(center, r, st);
    painter.line_segment(
        [
            Pos2::new(center.x - r * 0.68, center.y - r * 0.68),
            Pos2::new(center.x + r * 0.68, center.y + r * 0.68),
        ],
        st,
    );
}

/// Kleines Regler-Icon für "Erweiterte Einstellungen...".
pub fn draw_sliders_icon(painter: &Painter, center: Pos2, color: Color32) {
    let st = Stroke::new(1.3_f32, color);
    for (dy, knob_dx) in [(-3.5_f32, -2.5_f32), (0.0_f32, 2.5_f32), (3.5_f32, -1.0_f32)] {
        let y = center.y + dy;
        painter.line_segment(
            [Pos2::new(center.x - 6.0, y), Pos2::new(center.x + 6.0, y)],
            st,
        );
        painter.circle_filled(Pos2::new(center.x + knob_dx, y), 1.9, color);
    }
}
