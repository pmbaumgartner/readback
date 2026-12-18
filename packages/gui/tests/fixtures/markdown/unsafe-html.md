# Unsafe HTML

<script>window.__readbackXss = 1</script>

<img src="x" onerror="window.__readbackXss = 2">

[click](javascript:window.__readbackXss=3)

<iframe src="https://example.com"></iframe>
