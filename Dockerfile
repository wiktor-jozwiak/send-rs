FROM rust:1-trixie AS build
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown && cargo install wasm-bindgen-cli --version 0.2.131 --locked
COPY Cargo.toml Cargo.lock build-web.sh ./
COPY crates crates
COPY static static
RUN ./build-web.sh
RUN cargo build --locked --release -p send-server
COPY public/locales public/locales
COPY assets assets
RUN apt-get update && apt-get install -y --no-install-recommends brotli \
    && find static assets public/locales -type f \( -name '*.html' -o -name '*.css' -o -name '*.js' \
       -o -name '*.wasm' -o -name '*.svg' -o -name '*.ftl' \) -exec brotli -kf -q 11 {} \; -exec gzip -kf -9 {} \;

FROM debian:13
WORKDIR /app
COPY --from=build /src/target/release/send-server /usr/local/bin/send-server
COPY --from=build /src/static static
COPY --from=build /src/public/locales public/locales
COPY --from=build /src/assets assets
RUN mkdir data && chown 10001:10001 data
USER 10001:10001
ENV IP_ADDRESS=0.0.0.0 PORT=1443
EXPOSE 1443
CMD ["send-server"]
