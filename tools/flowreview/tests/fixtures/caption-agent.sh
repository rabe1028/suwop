set -eu
echo called >> calls
echo diagnostic >&2
read -r init
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}}}}'
read -r session
printf '%s\n' "$session" >> sessions
echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fixture"}}'
read -r prompt
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fixture","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\"summary\":\"CLI result\",\"changes\":[],\"impact\":\"none\"}"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
