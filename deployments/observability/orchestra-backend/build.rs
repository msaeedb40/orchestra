fn main() -> Result<(), Box<dyn std::error::Error>> {
    let proto_root = "../../../proto";
    let protos = [
        "../../../proto/orchestra/common/v1/common.proto",
        "../../../proto/orchestra/dataplane/v1/dataplane.proto",
        "../../../proto/orchestra/diagnostics/v1/diagnostics.proto",
        "../../../proto/orchestra/events/v1/events.proto",
        "../../../proto/observability/v1/metrics.proto",
        "../../../proto/observability/v1/flows.proto",
        "../../../proto/observability/v1/telemetry.proto",
    ];

    for proto in &protos {
        println!("cargo:rerun-if-changed={proto}");
    }

    tonic_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(&protos, &[proto_root])?;

    Ok(())
}
