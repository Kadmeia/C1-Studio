// Ceva DPDFNet8 HR, mono 48 kHz. A 20 ms Vorbis window advances by 10 ms.
// The ONNX graph carries its own recurrent state layout and normalisation seeds.
use realfft::{num_complex::Complex32, ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;
use tract_onnx::prelude::*;
const WEIGHTS: &[u8] = include_bytes!("models/dpdfnet8_48khz_hr.onnx");
pub struct Hr {
    net: TypedSimpleState,
    state: Option<TValue>,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<Complex32>,
    bins: Vec<Complex32>,
    window: [f32; 960],
    previous: [f32; 480],
    tail: [f32; 480],
}
impl Hr {
    pub fn new() -> TractResult<Box<Self>> {
        let onnx = tract_onnx::onnx();
        let mut reader = WEIGHTS;
        let proto = onnx.proto_model_for_read(&mut reader)?;
        let field = |key: &str| {
            proto
                .metadata_props
                .iter()
                .find(|p| p.key == key)
                .map(|p| p.value.as_str())
                .unwrap_or("")
        };
        let mut init = Vec::new();
        for key in ["erb_norm_init", "spec_norm_init"] {
            for v in field(key).split(',') {
                init.push(v.parse::<f32>()?)
            }
        }
        assert_eq!(init.len(), 577);
        assert_eq!(field("state_size"), "90228");
        init.resize(90228, 0.);
        let state = Some(Tensor::from_shape(&[init.len()], &init)?.into());
        let net = TypedSimpleState::new(
            &onnx
                .model_for_proto_model(&proto)?
                .into_optimized()?
                .into_runnable()?,
        )?;
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(960);
        let inverse = planner.plan_fft_inverse(960);
        let scratch =
            vec![Complex32::default(); forward.get_scratch_len().max(inverse.get_scratch_len())];
        let bins = forward.make_output_vec();
        let window = std::array::from_fn(|i| {
            let w = (std::f64::consts::PI * (i as f64 + 0.5) / 960.).sin();
            (std::f64::consts::FRAC_PI_2 * w * w).sin() as f32
        });
        Ok(Box::new(Self {
            net,
            state,
            forward,
            inverse,
            scratch,
            bins,
            window,
            previous: [0.; 480],
            tail: [0.; 480],
        }))
    }
    pub fn process(&mut self, input: &[f32; 480], output: &mut [f32; 480]) -> TractResult<()> {
        let mut frame = [0.; 960];
        for i in 0..480 {
            frame[i] = self.previous[i] * self.window[i];
            frame[480 + i] = input[i] * self.window[480 + i];
        }
        self.previous = *input;
        self.forward
            .process_with_scratch(&mut frame, &mut self.bins, &mut self.scratch)?;
        let mut packed = [0.; 962];
        for (p, b) in packed.chunks_exact_mut(2).zip(&self.bins) {
            p[0] = b.re;
            p[1] = b.im
        }
        let spec = Tensor::from_shape(&[1, 1, 481, 2], &packed)?;
        // The inter-frame state is explicit in state_in. Reset the internal
        // bidirectional GRUs that scan frequency bins within a single frame.
        self.net.reset_state()?;
        let mut result = self
            .net
            .run(tvec![spec.into(), self.state.take().unwrap()])?;
        self.state = result.pop();
        let view = result[0].try_as_plain_ram()?;
        for (p, b) in view.as_slice::<f32>()?.chunks_exact(2).zip(&mut self.bins) {
            *b = Complex32::new(p[0], p[1])
        }
        self.bins[0].im = 0.;
        self.bins[480].im = 0.;
        self.inverse
            .process_with_scratch(&mut self.bins, &mut frame, &mut self.scratch)?;
        for i in 0..480 {
            output[i] = frame[i] * self.window[i] / 960. + self.tail[i];
            self.tail[i] = frame[i + 480] * self.window[i + 480] / 960.;
        }
        Ok(())
    }
}
