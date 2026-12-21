# End-to-end click-through

Scripted mouse and keyboard input, replayed inside the app (window 1600×900, coordinates in logical
pixels). Screenshots land in `target/e2e/`; look at them afterwards.

```sh
mkdir -p target/e2e
cargo run --release -- --drive e2e/walkthrough.txt     # menu, Sun click, go-to date, speed slider,
                                                      # bad date, Esc, sandbox bad/good "Add body"
cargo run --release -- --drive e2e/click_planets.txt   # click the Sun, then Earth -> info panels
cargo run --release -- --drive e2e/minors.txt          # far-date warning; user body named "Sun"
cargo run --release -- --drive e2e/features.txt        # moons, Earth night side, labels + Bodies list,
                                                      # reverse time, real sizes
```
