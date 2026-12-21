// Generated from crates/ferritron-core/src/abi_layout.rs by
// `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout`. Do not edit.
// The C ABI's wasm32 layout: byte sizes and field offsets.

export const ABI_VERSION = 3;
export const MAX_PARAM_QUEUES = 256;

export const LAYOUT = {
  str: { sizeof: 8, "ptr": 0, "len": 4 },
  plugin_info: { sizeof: 108, "id": 0, "name": 8, "vendor": 16, "version": 24, "url": 32, "email": 40, "kind": 48, "class_id": 52, "isolation": 68, "vst3_subcategories": 72, "clap_features": 80, "audio_flags": 88, "min_channels": 92, "max_channels": 96, "sidechain_channels": 100, "vst2_id": 104 },
  param_info: { sizeof: 40, "id": 0, "name": 4, "unit": 12, "step_count": 20, "default_normalized": 24, "flags": 32 },
  event: { sizeof: 24, "offset": 0, "type": 4, "data": 8, "data.param.id": 8, "data.param.normalized": 16, "data.note.note_id": 8, "data.note.channel": 12, "data.note.key": 14, "data.note.velocity": 16, "data.midi.status": 8, "data.midi.channel": 9, "data.midi.data1": 10, "data.midi.data2": 11, "data.voice.note_id": 8, "data.voice.target": 12, "data.voice.value": 16, "data.voice.key": 20, "data.voice.channel": 21, "data.voice.reserved": 22 },
  voices_api: { sizeof: 4, "capacity": 0 },
  role_api: { sizeof: 8, "struct_size": 0, "set_role": 4 },
  param_labels_api: { sizeof: 16, "struct_size": 0, "name": 4, "flags": 8, "format": 12 },
  param_point: { sizeof: 16, "offset": 0, "reserved": 4, "normalized": 8 },
  param_queue: { sizeof: 12, "id": 0, "count": 4, "points": 8 },
  describe_api: { sizeof: 4, "describe": 0 },
  sleep_api: { sizeof: 4, "tail": 0 },
  ara_api: { sizeof: 20, "get_factory": 0, "bind": 4, "set_rendering": 8, "render": 12, "release": 16 },
  editor_size_api: { sizeof: 8, "get": 0, "set": 4 },
  host_callbacks: { sizeof: 8, "ctx": 0, "edited": 4 },
  host_api: { sizeof: 8, "attach": 0, "set_track_name": 4 },
  host_callbacks2: { sizeof: 12, "ctx": 0, "edit": 4, "request_process": 8 },
  host_api2: { sizeof: 4, "attach": 0 },
  track_info: { sizeof: 32, "flags": 0, "name": 4, "color": 12, "index": 16, "kind": 20, "location": 24, "channels": 28 },
  track_api: { sizeof: 4, "set_track_info": 0 },
  transport: { sizeof: 56, "flags": 0, "numerator": 4, "denominator": 6, "tempo": 8, "position_beats": 16, "bar_start_beats": 24, "position_samples": 32, "loop_start": 40, "loop_end": 48 },
  main_api: { sizeof: 8, "take_requests": 0, "pending": 4 },
  layout_api: { sizeof: 4, "set": 0 },
  render_api: { sizeof: 4, "set_offline": 0 },
  latency_api: { sizeof: 4, "get": 0 },
  view_host: { sizeof: 24, "ctx": 0, "get_param": 4, "begin_edit": 8, "perform_edit": 12, "end_edit": 16, "request_resize": 20 },
  view_api: { sizeof: 36, "width": 0, "height": 4, "min_width": 8, "min_height": 12, "max_width": 16, "max_height": 20, "open": 24, "close": 28, "set_size": 32 },
  view_limits: { sizeof: 24, "min_width": 0, "min_height": 4, "max_width": 8, "max_height": 12, "aspect_width": 16, "aspect_height": 20 },
  view_limits_api: { sizeof: 4, "get": 0 },
  executor: { sizeof: 8, "ctx": 0, "run": 4 },
  process_data: { sizeof: 72, "size": 0, "frames": 4, "num_channels": 8, "num_events": 12, "channels": 16, "events": 20, "executor": 24, "out_events": 28, "out_capacity": 32, "num_queues": 36, "queues": 40, "sidechain": 44, "transport": 48, "silent_inputs": 56, "num_sidechain": 64, "flags": 68 },
  process_result: { sizeof: 8, "status": 0, "out_count": 4 },
  plugin_api: { sizeof: 76, "struct_size": 0, "abi_version": 4, "info": 8, "create": 12, "destroy": 16, "param_count": 20, "param_info": 24, "get_param": 28, "set_param": 32, "to_plain": 36, "to_normalized": 40, "format_param": 44, "parse_param": 48, "activate": 52, "process": 56, "save_state": 60, "load_state": 64, "get_extension": 68, "reset": 72 },
};
