#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CoreFoundation.h>
#include <stdlib.h>

static const AudioObjectPropertyAddress output = {
    kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain
};
static bool has_output(AudioDeviceID device) {
    AudioObjectPropertyAddress streams = {kAudioDevicePropertyStreams, kAudioDevicePropertyScopeOutput, kAudioObjectPropertyElementMain};
    UInt32 size = 0;
    return AudioObjectGetPropertyDataSize(device, &streams, 0, NULL, &size) == noErr && size != 0;
}
int32_t atrium_set_output(AudioDeviceID device) {
    if (!has_output(device)) return kAudioHardwareBadDeviceError;
    return AudioObjectSetPropertyData(kAudioObjectSystemObject, &output, 0, NULL, sizeof(device), &device);
}
// The callback copies the UTF-8 name synchronously before the stack frame returns.
int32_t atrium_outputs(void *context, void (*visit)(void*, UInt32, const char*, bool)) {
    AudioObjectPropertyAddress devices = {kAudioHardwarePropertyDevices,kAudioObjectPropertyScopeGlobal,kAudioObjectPropertyElementMain};
    AudioObjectPropertyAddress label = {kAudioObjectPropertyName,kAudioObjectPropertyScopeGlobal,kAudioObjectPropertyElementMain};
    AudioDeviceID active = 0;
    UInt32 size = sizeof(active);
    OSStatus status = AudioObjectGetPropertyData(kAudioObjectSystemObject,&output,0,NULL,&size,&active);
    if (status) return status;
    status = AudioObjectGetPropertyDataSize(kAudioObjectSystemObject,&devices,0,NULL,&size);
    if (status || !size) return status;
    AudioDeviceID *ids = malloc(size);
    if (!ids) return -1;
    status = AudioObjectGetPropertyData(kAudioObjectSystemObject,&devices,0,NULL,&size,ids);
    if (!status) {
        for (UInt32 i = 0; i < size/sizeof(*ids); ++i) {
            if (!has_output(ids[i])) continue;
            CFStringRef name = NULL;
            UInt32 bytes = sizeof(name);
            if (AudioObjectGetPropertyData(ids[i], &label,0,NULL,&bytes,&name) || !name) continue;
            char text[1024];
            if (CFStringGetCString(name,text,sizeof(text),kCFStringEncodingUTF8))
                visit(context,ids[i],text,ids[i]==active);
            CFRelease(name);
        }
    }
    free(ids);
    return status;
}
