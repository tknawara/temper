use super::Shared;
use serde_json::{Map, Value};
use std::sync::Arc;
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

pub(super) struct Adapter(pub Arc<Shared>);
#[derive(Default)]
struct Fields(Map<String, Value>);
impl Visit for Fields {
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().into(), value.into());
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0
            .insert(field.name().into(), format!("{value:?}").into());
    }
}
impl<S> Layer<S> for Adapter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut fields = Fields::default();
        attrs.record(&mut fields);
        fields
            .0
            .insert("operation".into(), attrs.metadata().name().into());
        if let Some(span) = ctx.span(id) {
            self.0.emit(
                "info",
                attrs.metadata().target(),
                "span.start",
                Value::Object(fields.0),
                Some(id.into_u64()),
                span.parent().map(|parent| parent.id().into_u64()),
            );
        }
    }
    fn on_close(&self, id: tracing::span::Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(&id) {
            self.0.emit(
                "info",
                span.metadata().target(),
                "span.end",
                serde_json::json!({"operation":span.metadata().name()}),
                Some(id.into_u64()),
                span.parent().map(|parent| parent.id().into_u64()),
            );
        }
    }
    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut visitor = Fields::default();
        event.record(&mut visitor);
        let kind = visitor
            .0
            .remove("event")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "tracing.message".into());
        let mut fields = visitor
            .0
            .remove("facts")
            .and_then(|value| {
                value
                    .as_str()
                    .and_then(|text| serde_json::from_str::<Map<String, Value>>(text).ok())
            })
            .unwrap_or_default();
        fields.extend(visitor.0);
        let current = ctx.event_span(event);
        let span = current.as_ref().map(|span| span.id().into_u64());
        let parent = current
            .and_then(|span| span.parent())
            .map(|span| span.id().into_u64());
        self.0.emit(
            event.metadata().level().as_str(),
            event.metadata().target(),
            &kind,
            Value::Object(fields),
            span,
            parent,
        );
    }
}
