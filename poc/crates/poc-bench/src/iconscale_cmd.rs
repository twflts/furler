//! PoC-13: 面積平均の縮小（案 A）の計算の時間。 OS に依存しない部分だけを測る（画素の取得と描画は含まない）。

use poc_core::iconscale::downscale_area;
use std::time::Instant;

/// 元の大きさと縮小後の大きさの組ごとに、1 回の縮小の時間（マイクロ秒）を表示する。
pub fn run(iterations: usize) -> Result<(), String> {
    println!("src -> dst   us/scale  (iterations {iterations})");
    for (s, d) in [(32, 24), (48, 36), (48, 30), (48, 40), (72, 54), (96, 72), (256, 56)] {
        // 縁を含む模様（透明と半透明の混在）にする。 一様な画像だと、計算の量は同じでも、結果の確かめができない。
        let src: Vec<u32> = (0..s * s).map(|i| (i as u32).wrapping_mul(2_654_435_761) | 0x0100_0000).collect();
        let mut sink = 0u32;
        let t = Instant::now();
        for _ in 0..iterations {
            let out = downscale_area(&src, s, s, d, d);
            sink = sink.wrapping_add(out[out.len() / 2]);
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / iterations as f64;
        println!("{s:>3} -> {d:<3} {us:>9.2}  (check {sink:08x})");
    }
    Ok(())
}
