//! MCP server implementation for RabenFolio (16 tools, 2 static resources,
//! 3 RFC 6570 dynamic resource templates, stdio & loopback HTTP transports).

pub mod resources;
pub mod server;
pub mod tools;
pub mod transport_http;
pub mod transport_stdio;

pub use raben_core::tools::ToolRegistry;
pub use server::McpServer;

pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
pub const MCP_FALLBACK_PROTOCOL_VERSION: &str = "2025-03-26";
