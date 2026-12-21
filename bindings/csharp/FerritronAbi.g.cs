// Generated from crates/ferritron-core/src/abi_layout.rs by
// `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout`. Do not edit.
// The C ABI's layout on 64-bit targets (x64, arm64): use these in FieldOffset and size checks.

namespace Ferritron;

/// Sizes and field offsets of ferritron_abi.h (64-bit).
public static class AbiLayout
{
    public const uint AbiVersion = 3;

    public static class Str
    {
        public const int SizeOf = 16;
        public const int Ptr = 0;
        public const int Len = 8;
    }
    public static class PluginInfo
    {
        public const int SizeOf = 176;
        public const int Id = 0;
        public const int Name = 16;
        public const int Vendor = 32;
        public const int Version = 48;
        public const int Url = 64;
        public const int Email = 80;
        public const int Kind = 96;
        public const int ClassId = 100;
        public const int Isolation = 116;
        public const int Vst3Subcategories = 120;
        public const int ClapFeatures = 136;
        public const int AudioFlags = 152;
        public const int MinChannels = 156;
        public const int MaxChannels = 160;
        public const int SidechainChannels = 164;
        public const int Vst2Id = 168;
    }
    public static class ParamInfo
    {
        public const int SizeOf = 64;
        public const int Id = 0;
        public const int Name = 8;
        public const int Unit = 24;
        public const int StepCount = 40;
        public const int DefaultNormalized = 48;
        public const int Flags = 56;
    }
    public static class Event
    {
        public const int SizeOf = 24;
        public const int Offset = 0;
        public const int Type = 4;
        public const int Data = 8;
        public const int DataParamId = 8;
        public const int DataParamNormalized = 16;
        public const int DataNoteNoteId = 8;
        public const int DataNoteChannel = 12;
        public const int DataNoteKey = 14;
        public const int DataNoteVelocity = 16;
        public const int DataMidiStatus = 8;
        public const int DataMidiChannel = 9;
        public const int DataMidiData1 = 10;
        public const int DataMidiData2 = 11;
        public const int DataVoiceNoteId = 8;
        public const int DataVoiceTarget = 12;
        public const int DataVoiceValue = 16;
        public const int DataVoiceKey = 20;
        public const int DataVoiceChannel = 21;
        public const int DataVoiceReserved = 22;
    }
    public static class VoicesApi
    {
        public const int SizeOf = 8;
        public const int Capacity = 0;
    }
    public static class RoleApi
    {
        public const int SizeOf = 16;
        public const int StructSize = 0;
        public const int SetRole = 8;
    }
    public static class ParamLabelsApi
    {
        public const int SizeOf = 32;
        public const int StructSize = 0;
        public const int Name = 8;
        public const int Flags = 16;
        public const int Format = 24;
    }
    public static class ParamPoint
    {
        public const int SizeOf = 16;
        public const int Offset = 0;
        public const int Reserved = 4;
        public const int Normalized = 8;
    }
    public static class ParamQueue
    {
        public const int SizeOf = 16;
        public const int Id = 0;
        public const int Count = 4;
        public const int Points = 8;
    }
    public static class DescribeApi
    {
        public const int SizeOf = 8;
        public const int Describe = 0;
    }
    public static class SleepApi
    {
        public const int SizeOf = 8;
        public const int Tail = 0;
    }
    public static class AraApi
    {
        public const int SizeOf = 40;
        public const int GetFactory = 0;
        public const int Bind = 8;
        public const int SetRendering = 16;
        public const int Render = 24;
        public const int Release = 32;
    }
    public static class EditorSizeApi
    {
        public const int SizeOf = 16;
        public const int Get = 0;
        public const int Set = 8;
    }
    public static class HostCallbacks
    {
        public const int SizeOf = 16;
        public const int Ctx = 0;
        public const int Edited = 8;
    }
    public static class HostApi
    {
        public const int SizeOf = 16;
        public const int Attach = 0;
        public const int SetTrackName = 8;
    }
    public static class HostCallbacks2
    {
        public const int SizeOf = 24;
        public const int Ctx = 0;
        public const int Edit = 8;
        public const int RequestProcess = 16;
    }
    public static class HostApi2
    {
        public const int SizeOf = 8;
        public const int Attach = 0;
    }
    public static class TrackInfo
    {
        public const int SizeOf = 48;
        public const int Flags = 0;
        public const int Name = 8;
        public const int Color = 24;
        public const int Index = 28;
        public const int Kind = 32;
        public const int Location = 36;
        public const int Channels = 40;
    }
    public static class TrackApi
    {
        public const int SizeOf = 8;
        public const int SetTrackInfo = 0;
    }
    public static class Transport
    {
        public const int SizeOf = 56;
        public const int Flags = 0;
        public const int Numerator = 4;
        public const int Denominator = 6;
        public const int Tempo = 8;
        public const int PositionBeats = 16;
        public const int BarStartBeats = 24;
        public const int PositionSamples = 32;
        public const int LoopStart = 40;
        public const int LoopEnd = 48;
    }
    public static class MainApi
    {
        public const int SizeOf = 16;
        public const int TakeRequests = 0;
        public const int Pending = 8;
    }
    public static class LayoutApi
    {
        public const int SizeOf = 8;
        public const int Set = 0;
    }
    public static class RenderApi
    {
        public const int SizeOf = 8;
        public const int SetOffline = 0;
    }
    public static class LatencyApi
    {
        public const int SizeOf = 8;
        public const int Get = 0;
    }
    public static class ViewHost
    {
        public const int SizeOf = 48;
        public const int Ctx = 0;
        public const int GetParam = 8;
        public const int BeginEdit = 16;
        public const int PerformEdit = 24;
        public const int EndEdit = 32;
        public const int RequestResize = 40;
    }
    public static class ViewApi
    {
        public const int SizeOf = 48;
        public const int Width = 0;
        public const int Height = 4;
        public const int MinWidth = 8;
        public const int MinHeight = 12;
        public const int MaxWidth = 16;
        public const int MaxHeight = 20;
        public const int Open = 24;
        public const int Close = 32;
        public const int SetSize = 40;
    }
    public static class ViewLimits
    {
        public const int SizeOf = 24;
        public const int MinWidth = 0;
        public const int MinHeight = 4;
        public const int MaxWidth = 8;
        public const int MaxHeight = 12;
        public const int AspectWidth = 16;
        public const int AspectHeight = 20;
    }
    public static class ViewLimitsApi
    {
        public const int SizeOf = 8;
        public const int Get = 0;
    }
    public static class Executor
    {
        public const int SizeOf = 16;
        public const int Ctx = 0;
        public const int Run = 8;
    }
    public static class ProcessData
    {
        public const int SizeOf = 96;
        public const int Size = 0;
        public const int Frames = 4;
        public const int NumChannels = 8;
        public const int NumEvents = 12;
        public const int Channels = 16;
        public const int Events = 24;
        public const int Executor = 32;
        public const int OutEvents = 40;
        public const int OutCapacity = 48;
        public const int NumQueues = 52;
        public const int Queues = 56;
        public const int Sidechain = 64;
        public const int Transport = 72;
        public const int SilentInputs = 80;
        public const int NumSidechain = 88;
        public const int Flags = 92;
    }
    public static class ProcessResult
    {
        public const int SizeOf = 8;
        public const int Status = 0;
        public const int OutCount = 4;
    }
    public static class PluginApi
    {
        public const int SizeOf = 144;
        public const int StructSize = 0;
        public const int AbiVersion = 4;
        public const int Info = 8;
        public const int Create = 16;
        public const int Destroy = 24;
        public const int ParamCount = 32;
        public const int ParamInfo = 40;
        public const int GetParam = 48;
        public const int SetParam = 56;
        public const int ToPlain = 64;
        public const int ToNormalized = 72;
        public const int FormatParam = 80;
        public const int ParseParam = 88;
        public const int Activate = 96;
        public const int Process = 104;
        public const int SaveState = 112;
        public const int LoadState = 120;
        public const int GetExtension = 128;
        public const int Reset = 136;
    }
}
