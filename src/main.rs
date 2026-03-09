mod camera;
mod engine;
mod renderer;
mod world;

fn main() {
    env_logger::init();
    pollster::block_on(run());
}

async fn run() {
    let (engine, event_loop) = engine::Engine::new("MyEngine", 1280, 720).await;
    engine.run(event_loop);
}