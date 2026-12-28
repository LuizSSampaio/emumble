use pipewire::spa::param::ParamType;
use pipewire::spa::param::format::{MediaSubtype, MediaType};
use pipewire::spa::param::format_utils::parse_format;
use pipewire::spa::pod::deserialize::PodDeserializer;
use pipewire::spa::pod::{ChoiceValue, Value};
use pipewire::spa::sys;
use pipewire::spa::utils::{ChoiceEnum, SpaTypes};

use super::{build_buffers_pod, build_enum_format_pod};

#[test]
fn enum_format_pod_parses_as_video_raw_with_required_properties() {
    let bytes = build_enum_format_pod(60);
    let pod = pipewire::spa::pod::Pod::from_bytes(&bytes).expect("valid pod");
    assert_eq!(
        parse_format(pod).expect("video raw format"),
        (MediaType::Video, MediaSubtype::Raw)
    );
    let (_, value) = PodDeserializer::deserialize_any_from(&bytes).expect("deserialize pod");
    let Value::Object(obj) = value else {
        panic!("expected object pod, got {value:?}");
    };
    assert_eq!(obj.type_, SpaTypes::ObjectParamFormat.as_raw());
    assert_eq!(obj.id, ParamType::EnumFormat.as_raw());
    assert_eq!(obj.properties.len(), 5);
}

#[test]
fn buffers_pod_requests_only_mappable_shared_memory_types() {
    let bytes = build_buffers_pod();
    let (_, value) = PodDeserializer::deserialize_any_from(&bytes).expect("deserialize pod");
    let Value::Object(obj) = value else {
        panic!("expected object pod, got {value:?}");
    };
    assert_eq!(obj.type_, SpaTypes::ObjectParamBuffers.as_raw());
    assert_eq!(obj.id, ParamType::Buffers.as_raw());
    let prop = obj
        .properties
        .iter()
        .find(|p| p.key == sys::SPA_PARAM_BUFFERS_dataType)
        .expect("dataType property");
    let expected = (1i32 << sys::SPA_DATA_MemFd) | (1i32 << sys::SPA_DATA_MemPtr);
    let Value::Choice(ChoiceValue::Int(choice)) = &prop.value else {
        panic!("expected Int flags choice, got {:?}", prop.value);
    };
    let ChoiceEnum::Flags { default, flags } = &choice.1 else {
        panic!("expected flags choice, got {:?}", choice.1);
    };
    assert_eq!(*default, expected);
    assert!(flags.is_empty());
    assert_eq!(
        expected & (1i32 << sys::SPA_DATA_DmaBuf),
        0,
        "DMA-BUF must not be requested"
    );
}
