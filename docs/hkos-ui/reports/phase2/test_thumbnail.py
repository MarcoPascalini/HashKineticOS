from pathlib import Path
import subprocess, tempfile
src=Path('kernel/src/ui/explorer_ui.rs').read_text(encoding='utf-8')
with tempfile.TemporaryDirectory() as tmp:
    source=Path(tmp)/'thumbnail.rs'
    source.write_text(src[src.index('fn bmp_thumbnail'):src.index('fn image_thumbnail')]+"""
#[test]
fn bmp_bounds_and_orientation() {
    for step in [3usize,4] {
        let mut b=vec![0u8;62];
        b[0..2].copy_from_slice(b"BM");
        b[10]=54;b[14]=40;b[18]=1;b[22]=2;b[26]=1;b[28]=(step*8) as u8;
        b[54]=255;b[60]=255;
        assert_eq!(bmp_thumbnail(&b),Some((1,2,vec![0xff0000,255])));
        for n in 0..b.len(){assert_eq!(bmp_thumbnail(&b[..n]),None);}
        b[22..26].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(bmp_thumbnail(&b),Some((1,2,vec![255,0xff0000])));
        b[30]=1;assert!(bmp_thumbnail(&b).is_none());
        b[30]=0;b[10]=48;assert!(bmp_thumbnail(&b).is_none());
        b[10]=54;b[22..26].copy_from_slice(&i32::MIN.to_le_bytes());assert!(bmp_thumbnail(&b).is_none());
    }
}
#[test]
fn thumbnail_scale(){
    let mut b=vec![0u8;54+400*200*4];
    b[0..2].copy_from_slice(b"BM");
    b[10]=54;b[14]=40;b[18..22].copy_from_slice(&400u32.to_le_bytes());b[22]=200;b[26]=1;b[28]=32;
    let (w,h,p)=bmp_thumbnail(&b).unwrap();
    assert_eq!((w,h,p.len()),(192,96,192*96));
}
""")

    exe = Path(tmp)/'thumbnail_tests.exe'
    subprocess.run(['rustc','--edition','2021','--test',str(source),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True)
