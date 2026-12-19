// rustc --edition 2021 --test tools/dx_shader_host.rs -o build/dx_shader_host.exe
#![allow(dead_code)]
mod dx_shader_fixture;
extern crate alloc;
#[path = "../kernel/src/pure/vulkan_icd.rs"]
mod vulkan_icd;
#[test]
fn sdk_test() {
    use vulkan_icd::*;
    let vs = DxbcProgram::decode(dx_shader_fixture::VS, false).unwrap();
    let ps = DxbcProgram::decode(dx_shader_fixture::PS, true).unwrap();
    assert!(DxbcProgram::decode(dx_shader_fixture::VS, true).is_none());
    let mut ad =
        DxgiD3dAdapter::new(64, 64, VkFormat::R8G8B8A8Unorm, D3dFeatureLevel::Level11_0).unwrap();
    let vp = VkViewport {
        x: 0.,
        y: 0.,
        width: 64.,
        height: 64.,
        min_depth: 0.,
        max_depth: 1.,
    };
    let mut data = vec![];
    for (x, y) in [(-1., 1.), (1., 1.), (-1., -1.)] {
        data.extend_from_slice(
            &RasterVertex {
                x,
                y,
                z: 0.,
                w: 1.,
                r: 1.,
                g: 0.,
                b: 1.,
                a: 1.,
            }
            .to_bytes(),
        );
    }
    assert!(ad.draw_programmed(&data, 0, 32, 3, 4, vp, Some(&vs), Some(&ps)));
    assert!(ad.present().is_ok());
    let px = ad.presented_framebuffer().unwrap().2;
    assert_eq!(px[20 * 64 + 20], 0xff404080);
    assert_ne!(px[4 * 64 + 4], 0xff404080);
    let gray = DxbcProgram::decode(dx_shader_fixture::GRAY, true).unwrap();
    assert!(ad.draw_programmed(&data, 0, 32, 3, 4, vp, None, Some(&gray)));
    assert!(ad.present().is_ok());
    assert_eq!(
        ad.presented_framebuffer().unwrap().2[4 * 64 + 4],
        0xff808080
    );
}
