use std::{fs, time::Instant};
use voice::*;
fn main() {
    let input = fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let data: Vec<_> = input
        .chunks_exact(4)
        .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
        .collect();
    for (model, profile) in [(1, 0), (1, 1), (0, 1), (2, 1)] {
        voice_model(model);
        voice_profile(profile);
        let t = Instant::now();
        let ptr = voice_new();
        let init = t.elapsed();
        let mut out = data.clone();
        let mut times = vec![];
        for frame in out.chunks_exact_mut(480) {
            let tick = Instant::now();
            unsafe { voice_frame(ptr, frame.as_mut_ptr().cast()) }
            times.push(tick.elapsed().as_micros());
        }
        unsafe { voice_free(ptr) }
        times.sort_unstable();
        let n = times.len();
        println!("model={model} profile={profile} actual={} init={init:?}, avg={}us p99={}us max={}us missed={}",voice_deep_status(),times.iter().sum::<u128>()/n as u128,times[99*n/100],times[n-1],times.iter().filter(|v|**v>=10000).count());
        fs::write(
            format!("target/render-{model}-{profile}.f32"),
            out.into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
