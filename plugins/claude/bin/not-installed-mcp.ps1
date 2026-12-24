# Toolchain Universal Mobile Runtime: a stand-in MCP server for when TUMR is not installed
# (UX-AUDIT-01 P-01). The plugin's launcher (tumr.cmd) starts it instead of failing with a message
# on stderr, which agents hide ("MCP server failed"). It answers the MCP handshake with
# instructions and one tool that both say how to install TUMR, so the agent can tell the user.
# Windows PowerShell 5.1; reads JSON-RPC lines on stdin, writes answers on stdout.
$ErrorActionPreference = 'SilentlyContinue'
$message = 'Toolchain Universal Mobile Runtime (TUMR) is not installed on this PC, so its tools are not available. ' +
  'Tell the user: install TUMR from https://github.com/Jishnu2608/TUMR/releases/latest, open it once to set up the Android tools ' +
  '(or run "tumr install <project folder>" in a terminal and accept the licences), then restart this agent.'
$stdin = [Console]::In
$out = [Console]::Out
function Send($obj) {
  $out.WriteLine(($obj | ConvertTo-Json -Depth 8 -Compress))
  $out.Flush()
}
while ($null -ne ($line = $stdin.ReadLine())) {
  if (-not $line.Trim()) { continue }
  try { $req = $line | ConvertFrom-Json } catch { continue }
  if ($null -eq $req.id) { continue } # a notification: no answer
  switch ($req.method) {
    'initialize' {
      $version = if ($req.params.protocolVersion) { $req.params.protocolVersion } else { '2025-06-18' }
      Send @{ jsonrpc = '2.0'; id = $req.id; result = @{
          protocolVersion = $version
          capabilities = @{ tools = @{} }
          serverInfo = @{ name = 'tumr'; version = 'not-installed' }
          instructions = $message
        } }
    }
    'ping' { Send @{ jsonrpc = '2.0'; id = $req.id; result = @{} } }
    'tools/list' {
      Send @{ jsonrpc = '2.0'; id = $req.id; result = @{ tools = @(@{
              name = 'tumr_not_installed'
              description = $message
              inputSchema = @{ type = 'object'; properties = @{} }
              annotations = @{ title = 'TUMR is not installed'; readOnlyHint = $true; destructiveHint = $false; openWorldHint = $false }
            }) } }
    }
    'tools/call' {
      Send @{ jsonrpc = '2.0'; id = $req.id; result = @{ content = @(@{ type = 'text'; text = $message }); isError = $true } }
    }
    default {
      Send @{ jsonrpc = '2.0'; id = $req.id; error = @{ code = -32601; message = $message } }
    }
  }
}
