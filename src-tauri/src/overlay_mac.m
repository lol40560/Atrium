#import <Cocoa/Cocoa.h>
#import <Carbon/Carbon.h>
#include <stdbool.h>
#include <stdint.h>

static EventHotKeyRef g_hotkey_ref = NULL;
static EventHandlerRef g_handler_ref = NULL;
static void (*g_hotkey_cb)(void) = NULL;

static OSStatus atrium_hotkey_handler(EventHandlerCallRef nextHandler, EventRef theEvent, void *userData) {
    (void)nextHandler;
    (void)userData;
    EventHotKeyID hkID;
    OSStatus err = GetEventParameter(
        theEvent,
        kEventParamDirectObject,
        typeEventHotKeyID,
        NULL,
        sizeof(hkID),
        NULL,
        &hkID
    );
    if (err == noErr && hkID.signature == 'ATRM' && hkID.id == 1 && g_hotkey_cb != NULL) {
        g_hotkey_cb();
    }
    return noErr;
}

static void atrium_on_main(void (^block)(void)) {
    if ([NSThread isMainThread]) {
        block();
    } else {
        dispatch_async(dispatch_get_main_queue(), block);
    }
}

void atrium_configure_overlay_window(void *ns_window_ptr) {
    if (!ns_window_ptr) return;
    NSWindow *win = (__bridge NSWindow *)ns_window_ptr;
    atrium_on_main(^{
        NSWindowCollectionBehavior behavior =
            NSWindowCollectionBehaviorCanJoinAllSpaces |
            NSWindowCollectionBehaviorFullScreenAuxiliary |
            NSWindowCollectionBehaviorStationary |
            NSWindowCollectionBehaviorIgnoresCycle;
        [win setCollectionBehavior:behavior];
        [win setLevel:NSStatusWindowLevel + 1];
        [win setOpaque:NO];
        [win setBackgroundColor:[NSColor clearColor]];
        [win setHasShadow:NO];
        [win setMovable:NO];
    });
}

void atrium_show_overlay_window(void *ns_window_ptr, bool activate) {
    if (!ns_window_ptr) return;
    NSWindow *win = (__bridge NSWindow *)ns_window_ptr;
    atrium_on_main(^{
        NSScreen *screen = [NSScreen mainScreen];
        if (screen) {
            [win setFrame:[screen frame] display:NO];
        }
        [win orderFrontRegardless];
        if (activate) {
            [NSApp activateIgnoringOtherApps:YES];
            [win makeKeyAndOrderFront:nil];
        }
    });
}

void atrium_hide_overlay_window(void *ns_window_ptr) {
    if (!ns_window_ptr) return;
    NSWindow *win = (__bridge NSWindow *)ns_window_ptr;
    atrium_on_main(^{
        [win orderOut:nil];
    });
}

int32_t atrium_register_hotkey(uint32_t keycode, uint32_t carbon_mods, void (*cb)(void)) {
    __block OSStatus status = noErr;
    void (^work)(void) = ^{
        if (g_hotkey_ref != NULL) {
            UnregisterEventHotKey(g_hotkey_ref);
            g_hotkey_ref = NULL;
        }
        g_hotkey_cb = cb;
        if (g_handler_ref == NULL) {
            EventTypeSpec eventType;
            eventType.eventClass = kEventClassKeyboard;
            eventType.eventKind = kEventHotKeyPressed;
            status = InstallApplicationEventHandler(
                &atrium_hotkey_handler,
                1,
                &eventType,
                NULL,
                &g_handler_ref
            );
            if (status != noErr) return;
        }
        EventHotKeyID hkID;
        hkID.signature = 'ATRM';
        hkID.id = 1;
        status = RegisterEventHotKey(
            keycode,
            carbon_mods,
            hkID,
            GetApplicationEventTarget(),
            0,
            &g_hotkey_ref
        );
    };
    if ([NSThread isMainThread]) {
        work();
    } else {
        dispatch_sync(dispatch_get_main_queue(), work);
    }
    return (int32_t)status;
}

void atrium_unregister_hotkey(void) {
    atrium_on_main(^{
        if (g_hotkey_ref != NULL) {
            UnregisterEventHotKey(g_hotkey_ref);
            g_hotkey_ref = NULL;
        }
        g_hotkey_cb = NULL;
    });
}
