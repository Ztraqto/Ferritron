// The Cocoa view factory of Ferritron Audio Units. Hosts read its class name
// from kAudioUnitProperty_CocoaUI, find it in the bundle and ask it for the
// editor view; the view itself is made in Rust (ferritron_au_view).
//
// SPDX-License-Identifier: MIT OR Apache-2.0

#import <AppKit/AppKit.h>
#import <AudioToolbox/AudioToolbox.h>
#import <AudioToolbox/AUCocoaUIView.h>

// Rust (src/view.rs): an autoreleased view of `size` showing the editor of `unit`.
extern NSView* ferritron_au_view(AudioUnit unit, NSSize size);
typedef NSView* (*FerritronViewFactory)(AudioUnit unit, NSSize size);

// src/sys.rs: kFerritronProperty_ViewFactory, the unit's own ferritron_au_view.
enum { kFerritronProperty_ViewFactory = 64000 + 0x47 };

@interface FERRITRON_AU_VIEW_CLASS : NSObject <AUCocoaUIBase>
@end

@implementation FERRITRON_AU_VIEW_CLASS

- (unsigned)interfaceVersion {
    return 0;
}

- (NSString*)description {
    return @"Ferritron editor";
}

// The same plugin installed as AU and VST3 (one binary in both bundles) has this class twice in
// the process, and the runtime uses one of them: the view is made by the copy of the code the
// unit belongs to, not by this copy.
- (NSView*)uiViewForAudioUnit:(AudioUnit)unit withSize:(NSSize)size {
    FerritronViewFactory make = NULL;
    UInt32 bytes = sizeof(make);
    if (AudioUnitGetProperty(unit, kFerritronProperty_ViewFactory, kAudioUnitScope_Global, 0, &make, &bytes) != noErr || make == NULL) {
        make = ferritron_au_view;
    }
    return make(unit, size);
}

@end

// The class name hosts look up (+1, released by the host). Rust calls this,
// and that call is what keeps this object file, and with it the class, in the
// plugin: nothing else refers to it, and the linker drops unreferenced
// objects of a static library.
CFStringRef ferritron_au_view_class_name(void) {
    return (CFStringRef)CFBridgingRetain(NSStringFromClass([FERRITRON_AU_VIEW_CLASS class]));
}
