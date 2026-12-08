-- 2.1: 「发给 MCP」 is its own set of switches (pomelo-mcp, local agents and Muse), no longer 「发给云端」's. It starts as
-- a copy of 「发给云端」 as it is now (unset keys keep the same defaults in both).
INSERT OR IGNORE INTO preferences (key, value) SELECT 'mcp.allowed', value FROM preferences WHERE key = 'data.cloud';
