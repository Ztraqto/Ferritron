//! `Scene::commands`: what another renderer reads back.

use fng::{
    Affine, Color, Command, FillRule, LayerId, Paint, Path, Point, Rect, Scene, Stops, Stroke, Verb,
};

#[test]
fn the_commands_are_read_back_as_they_were_recorded() {
    let mut s = Scene::new();
    s.push_transform(Affine::scale(2.0, 2.0));
    s.fill_rect(Rect::new(1.0, 2.0, 3.0, 4.0), Color::WHITE);
    let mut p = Path::new();
    p.move_to(Point::new(0.0, 0.0))
        .line_to(Point::new(5.0, 0.0))
        .close();
    s.fill_path(&p, FillRule::EvenOdd, Color::BLACK);
    s.stroke_path(&p, &Stroke::width(3.0), Color::BLACK);
    s.layer(LayerId(1), (10.0, 20.0), 1, |l| {
        l.fill_rect(Rect::new(0.0, 0.0, 1.0, 1.0), Color::WHITE)
    });
    s.pop_transform();
    let c: Vec<_> = s.commands().collect();
    assert_eq!(c.len(), s.len());
    assert!(matches!(c[0], Command::PushTransform(t) if t == Affine::scale(2.0, 2.0)));
    assert!(
        matches!(c[1], Command::Rect { rect, paint: Paint::Solid(w) } if rect.w == 3.0 && *w == Color::WHITE)
    );
    assert!(
        matches!(c[2], Command::FillPath { verbs, points, rule: FillRule::EvenOdd, .. }
        if verbs == [Verb::Move, Verb::Line, Verb::Close] && points.len() == 2)
    );
    assert!(
        matches!(c[3], Command::StrokePath { stroke, points, .. } if stroke.width == 3.0 && points.len() == 2)
    );
    assert!(
        matches!(c[4], Command::Layer { size: (10.0, 20.0), scene } if scene.commands().count() == 1)
    );
    assert!(matches!(c[5], Command::PopTransform));
}

#[test]
fn a_gradients_stops_are_read_back() {
    let stops = Stops::two(Color::BLACK, Color::WHITE);
    let read: Vec<_> = stops.iter().collect();
    assert_eq!(read, [(0.0, Color::BLACK), (1.0, Color::WHITE)]);
}
