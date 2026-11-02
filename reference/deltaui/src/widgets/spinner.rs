//! A loading spinner that only animates while visible.

use std::any::TypeId;
use std::f64::consts::PI;

use masonry::accesskit::{Node, Role};
use masonry::core::{
    AccessCtx, ChildrenIds, LayoutCtx, MeasureCtx, NoAction, PaintCtx, PropertiesMut,
    PropertiesRef, RegisterCtx, Update, UpdateCtx, Widget,
};
use masonry::imaging::Painter;
use masonry::kurbo::{Arc, Axis, Cap, Size, Stroke, Vec2};
use masonry::layout::{LenReq, Length};
use masonry::properties::{AnimationDuration, TrackColor, TrackThickness};

/// Like Masonry's `Spinner`, but it stops requesting animation frames while hidden
/// (e.g. on an inactive tab), so an idle app doesn't keep redrawing.
#[derive(Default)]
pub struct SpinnerWidget {
    rotation: f64,
}

impl Widget for SpinnerWidget {
    type Action = NoAction;

    fn on_anim_frame(
        &mut self,
        ctx: &mut UpdateCtx<'_>,
        props: &mut PropertiesMut<'_>,
        interval: u64,
    ) {
        if ctx.is_stashed() {
            // Resumed by `StashedChanged(false)`.
            return;
        }
        let duration = props
            .get::<AnimationDuration>(ctx.property_cache())
            .seconds
            .max(0.01);
        self.rotation += (interval as f64) * 1e-9 / duration;
        ctx.request_anim_frame();
        ctx.request_paint_only();
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        match event {
            Update::WidgetAdded | Update::StashedChanged(false) => ctx.request_anim_frame(),
            _ => {}
        }
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn property_changed(&mut self, ctx: &mut UpdateCtx<'_>, property_type: TypeId) {
        if property_type == TypeId::of::<TrackColor>()
            || property_type == TypeId::of::<TrackThickness>()
        {
            ctx.request_paint_only();
        }
    }

    fn measure(
        &mut self,
        _: &mut MeasureCtx<'_>,
        _: &PropertiesRef<'_>,
        _: Axis,
        len_req: LenReq,
        cross_length: Option<Length>,
    ) -> Length {
        match len_req {
            LenReq::MinContent | LenReq::MaxContent => {
                cross_length.unwrap_or(Length::const_px(18.0))
            }
            LenReq::FitContent(space) => space,
        }
    }

    fn layout(&mut self, _: &mut LayoutCtx<'_>, _: &PropertiesRef<'_>, _: Size) {}

    fn paint(
        &mut self,
        ctx: &mut PaintCtx<'_>,
        props: &PropertiesRef<'_>,
        painter: &mut Painter<'_>,
    ) {
        let content = ctx.content_box();
        let radius = content.size().min_side() / 2.0;
        let center = content.center();
        let cache = ctx.property_cache();
        let colors = props.get::<TrackColor>(cache);
        let thickness = props.get::<TrackThickness>(cache).0.get().min(radius);
        let radii = Vec2::splat(radius - thickness / 2.0);
        let stroke = Stroke::new(thickness).with_caps(Cap::Round);
        painter
            .stroke(
                Arc::new(center, radii, 0.0, PI * 2.0, 0.0),
                &stroke,
                colors.inactive,
            )
            .draw();
        painter
            .stroke(
                Arc::new(center, radii, self.rotation * PI * 2.0, PI * 5.0 / 8.0, 0.0),
                &stroke,
                colors.active,
            )
            .draw();
    }

    fn accessibility_role(&self) -> Role {
        Role::ProgressIndicator
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, _: &mut Node) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::from_slice(&[])
    }
}
