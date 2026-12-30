//! Turns the checked-in descriptor set into messages and service traits.
//! `npm run gen` in webui/ writes it from proto/, so building this crate needs
//! neither buf nor protoc. CI checks that it is up to date.

fn main() {
    println!("cargo:rerun-if-changed=idp.binpb");
    connectrpc_build::Config::new()
        .files(&[
            "idp/v1/address.proto",
            "idp/v1/agent.proto",
            "idp/v1/channel.proto",
            "idp/v1/deletion.proto",
            "idp/v1/factor.proto",
            "idp/v1/health.proto",
            "idp/v1/join.proto",
            "idp/v1/log.proto",
            "idp/v1/me.proto",
            "idp/v1/move.proto",
            "idp/v1/notification.proto",
            "idp/v1/outpost.proto",
            "idp/v1/pairing.proto",
            "idp/v1/people.proto",
            "idp/v1/program.proto",
            "idp/v1/recovery.proto",
            "idp/v1/report.proto",
            "idp/v1/rights.proto",
            "idp/v1/settings.proto",
            "idp/v1/signin.proto",
            "idp/v1/upstream.proto",
            "idp/v1/visit.proto",
            "idp/v1/ways.proto",
        ])
        .descriptor_set("idp.binpb")
        .include_file("_connectrpc.rs")
        .compile()
        .expect("generate code from idp.binpb");
}
