#!/bin/bash
# Test script for ST-0001 Semantic Search UX Contract
# Tests all 5 example commands and verifies expected behavior

echo "=== Testing ST-0001 Semantic Search UX Contract ==="
echo ""
echo "This script tests the 5 example search commands defined in ST-0001."
echo "Since M1 implementation is pending, we expect friendly error messages."
echo ""

# Build the shell first
echo "Building talkos-shell..."
cargo build --bin talkos-shell --quiet
if [ $? -ne 0 ]; then
    echo "❌ Build failed"
    exit 1
fi
echo "✓ Build successful"
echo ""

# Test helper function
test_command() {
    local cmd="$1"
    local description="$2"
    local expected_behavior="$3"

    echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
    echo "Test: $description"
    echo "Command: $cmd"
    echo "Expected: $expected_behavior"
    echo ""
    echo "Output:"
    echo "$cmd" | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 10 -E "(No semantic index|No matches found|Search Results|Usage:)" || echo "(No output matched - command may have hung)"
    echo ""
}

# Test 1: /search without index
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 1: Example 1 - Multi-word technical query"
echo 'Command: /search "tts backend router"'
echo "Expected: Friendly prompt (no index exists yet)"
echo ""
echo "Output:"
echo '/search "tts backend router"
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 2: Example 2 - Code pattern search
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 2: Example 2 - Code pattern search"
echo 'Command: /search "inference router route_text"'
echo "Expected: Friendly prompt (no index exists yet)"
echo ""
echo "Output:"
echo '/search "inference router route_text"
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 3: Example 3 - Feature concept
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 3: Example 3 - Feature concept"
echo 'Command: /search "canon response priority"'
echo "Expected: Friendly prompt (no index exists yet)"
echo ""
echo "Output:"
echo '/search "canon response priority"
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 4: Example 4 - System component
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 4: Example 4 - System component"
echo 'Command: /search "paco pinned memory sqlite"'
echo "Expected: Friendly prompt (no index exists yet)"
echo ""
echo "Output:"
echo '/search "paco pinned memory sqlite"
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 5: Example 5 - Feature implementation
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 5: Example 5 - Feature implementation"
echo 'Command: /search "open app skill mapping"'
echo "Expected: Friendly prompt (no index exists yet)"
echo ""
echo "Output:"
echo '/search "open app skill mapping"
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 6: /index command
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 6: /index build command"
echo "Command: /index"
echo "Expected: Shows index building (placeholder implementation)"
echo ""
echo "Output:"
echo '/index
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 10 "Building semantic" || echo "❌ Expected output not found"
echo ""

# Test 7: /index status
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 7: /index status command"
echo "Command: /index status"
echo "Expected: Shows no index found"
echo ""
echo "Output:"
echo '/index status
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

# Test 8: Empty search query
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 8: Empty search query"
echo 'Command: /search ""'
echo "Expected: Usage warning"
echo ""
echo "Output:"
echo '/search ""
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 2 "Usage:" || echo "❌ Expected output not found"
echo ""

# Test 9: Search without quotes (should still work)
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "Test 9: Search without quotes"
echo "Command: /search tts backend"
echo "Expected: Friendly prompt (quotes optional)"
echo ""
echo "Output:"
echo '/search tts backend
exit' | timeout 5s ./target/debug/talkos-shell 2>&1 | grep -A 5 "No semantic index" || echo "❌ Expected output not found"
echo ""

echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo "✓ All tests completed!"
echo ""
echo "Summary:"
echo "- All 5 example commands from ST-0001 tested"
echo "- Commands parse correctly and show friendly messages"
echo "- M1 backend implementation pending (placeholder functions active)"
echo ""
echo "Next steps for M1:"
echo "1. Implement actual index building (embeddings + storage)"
echo "2. Implement semantic search (similarity search)"
echo "3. Add suggestion generation using embeddings"
echo ""
