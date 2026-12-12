"""Enable immutable, engine-owned BGRA images in a private copy of GPUI 0.2.2."""
from pathlib import Path


def apply(gpui: Path):
    path = gpui / "src/assets.rs"
    original = path.read_text(encoding="utf8")
    source = original

    def replace(before, after):
        nonlocal source
        if source.count(before) != 1:
            raise ValueError("Unexpected GPUI RenderImage implementation: " + before[:60])
        source = source.replace(before, after)

    replace("    data: SmallVec<[Frame; 1]>,", """    data: SmallVec<[Frame; 1]>,
    packed: Option<(Size<DevicePixels>, usize, Box<dyn AsRef<[u8]> + Send + Sync>)>,""")
    replace("            data: data.into(),", "            data: data.into(),\n            packed: None,")
    replace("    /// Convert this image into a byte slice.", """    /// Construct a single BGRA frame whose backing storage remains owned by its producer.
    pub fn from_bgra_owner(
        width: u32, height: u32, owner: impl AsRef<[u8]> + Send + Sync + 'static,
    ) -> Option<Self> {
        let dimensions = size(DevicePixels(i32::try_from(width).ok()?), DevicePixels(i32::try_from(height).ok()?));
        let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if len == 0 || owner.as_ref().len() != len { return None; }
        let mut image = Self::new(SmallVec::new());
        image.packed = Some((dimensions, len, Box::new(owner)));
        Some(image)
    }

    /// Convert this image into a byte slice.""")
    replace("        self.data\n            .get(frame_index)", """        if let Some((_, length, owner)) = &self.packed {
            let bytes = owner.as_ref().as_ref();
            return (frame_index == 0 && bytes.len() == *length).then_some(bytes);
        }
        self.data
            .get(frame_index)""")
    replace("        let (width, height) = self.data[frame_index]", """        if let Some((dimensions, _, _)) = &self.packed {
            assert_eq!(frame_index, 0);
            return *dimensions;
        }
        let (width, height) = self.data[frame_index]""")
    replace("        self.data[frame_index].delay()", """        if self.packed.is_some() {
            assert_eq!(frame_index, 0);
            return Delay::from_numer_denom_ms(0, 1);
        }
        self.data[frame_index].delay()""")
    replace("        self.data.len()", "        if self.packed.is_some() { 1 } else { self.data.len() }")
    if path.read_text(encoding="utf8") != original:
        raise RuntimeError("GPUI source changed while preparing BGRA support")
    path.write_text(source, encoding="utf8")
