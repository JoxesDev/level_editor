use egui::{Color32, ColorImage};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
};
use windows_sys::Win32::System::Threading::{
    OpenMutexW, ReleaseMutex, WaitForSingleObject, MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
};

const MAX_PIXELS: usize = 1920 * 1080;
const SLOT_BYTES: usize = size_of::<u64>() + MAX_PIXELS * 4;

pub struct SharedPreviewFrames {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    mutex: OwnedHandle,
}

impl SharedPreviewFrames {
    pub fn open(session: &str) -> Option<Self> {
        let name = format!("Local\\MusicGamePreview-{session}");
        let mutex_name: Vec<_> = format!("{name}-lock\0").encode_utf16().collect();
        let map_name: Vec<_> = format!("{name}-rgba\0").encode_utf16().collect();
        // The Player creates the mapping and mutex for this session before publishing frames.
        let mutex = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE, 0, mutex_name.as_ptr()) };
        if mutex.is_null() {
            return None;
        }
        let mutex = unsafe { OwnedHandle::from_raw_handle(mutex) };
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, map_name.as_ptr()) };
        if mapping.is_null() {
            return None;
        }
        let mapping = unsafe { OwnedHandle::from_raw_handle(mapping) };
        // The view keeps its own reference to the mapping after the handle closes.
        let view = unsafe { MapViewOfFile(mapping.as_raw_handle(), FILE_MAP_READ, 0, 0, 2 * SLOT_BYTES) };
        (!view.Value.is_null()).then(|| Self { view, mutex })
    }

    pub fn read(&self, frame: u64, size: [usize; 2], bottom_up: bool) -> Option<ColorImage> {
        let count = size[0].checked_mul(size[1])?;
        if count == 0 || count > MAX_PIXELS {
            return None;
        }
        let handle = self.mutex.as_raw_handle();
        if !matches!(unsafe { WaitForSingleObject(handle, 0) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return None;
        }
        let _lock = FrameLock(handle);
        let offset = (frame as usize % 2) * SLOT_BYTES;
        // Bounds were checked above. The same OS mutex prevents the Player from modifying the slot.
        let slot = unsafe { self.view.Value.cast::<u8>().add(offset) };
        let stored = unsafe { slot.cast::<u64>().read_unaligned() };
        if stored != frame {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(slot.add(size_of::<u64>()), count * 4) };
        Some(opaque_image(bytes, size, bottom_up))
    }
}

fn opaque_image(bytes: &[u8], size: [usize; 2], bottom_up: bool) -> ColorImage {
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for row in 0..size[1] {
        let row = if bottom_up { size[1] - 1 - row } else { row };
        let offset = row * size[0] * 4;
        pixels.extend(bytes[offset..offset + size[0] * 4].as_chunks::<4>().0.iter().map(|pixel| {
            Color32::from_rgb(pixel[0], pixel[1], pixel[2])
        }));
    }
    ColorImage { size, pixels }
}

struct FrameLock(HANDLE);
impl Drop for FrameLock {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0) };
    }
}

impl Drop for SharedPreviewFrames {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.view) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_image_handles_both_row_orders_and_ignores_unused_alpha() {
        let bytes = [255, 0, 0, 0, 0, 0, 255, 72];
        assert_eq!(opaque_image(&bytes, [1, 2], false).pixels, [Color32::RED, Color32::BLUE]);
        assert_eq!(opaque_image(&bytes, [1, 2], true).pixels, [Color32::BLUE, Color32::RED]);
    }
}
