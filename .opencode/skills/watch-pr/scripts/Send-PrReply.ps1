# Posts one reply on an inline review thread of a pull request, in the author's
# name, and can resolve that thread in the same run. watch-pr uses it only on
# threads a review bot started. This is the only watch-pr script that writes to
# GitHub. Prints a small JSON result.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $PullRequest,
    # databaseId of the thread's first comment; the REST API hangs replies off it.
    [Parameter(Mandatory)] [long] $ReplyTo,
    [Parameter(Mandatory)] [string] $Text,
    # GraphQL node id of the thread; required with -Resolve.
    [string] $Thread,
    [switch] $Resolve
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Invoke-GhCli {
    $output = & gh @args
    if ($LASTEXITCODE -ne 0) {
        throw "gh $($args -join ' ') exited with $LASTEXITCODE"
    }
    return $output
}

if ($Resolve -and -not $Thread) {
    throw '-Resolve needs -Thread.'
}

$repository = (Invoke-GhCli repo view --json nameWithOwner -q .nameWithOwner).Trim()

# A plain marker keeps an automated reply recognisable without pretending to be a
# person. It sits above the text, separated by an empty line.
$marker = '> Automated reply from the PR watcher, on the author''s behalf.'

# The body travels as a UTF-8 JSON file: `gh api -f body=` mangles non-ASCII on
# Windows, and the reply can contain any language.
$payloadFile = Join-Path ([System.IO.Path]::GetTempPath()) ("pr-reply-{0}.json" -f [guid]::NewGuid().ToString('n'))
try {
    $payload = @{ body = "$marker`n`n$Text" } | ConvertTo-Json -Compress
    [System.IO.File]::WriteAllText($payloadFile, $payload, [System.Text.UTF8Encoding]::new($false))

    $reply = (Invoke-GhCli api "repos/$repository/pulls/$PullRequest/comments/$ReplyTo/replies" --input $payloadFile) -join "`n" | ConvertFrom-Json
}
finally {
    Remove-Item -LiteralPath $payloadFile -ErrorAction SilentlyContinue
}

if (-not $reply.id) {
    throw 'GitHub returned no comment id for the reply.'
}

$threadClosed = $false
if ($Resolve) {
    $closeQuery = 'mutation CloseThread($thread: ID!) { resolveReviewThread(input: { threadId: $thread }) { thread { isResolved } } }'
    Invoke-GhCli api graphql -f "query=$closeQuery" -f "thread=$Thread" | Out-Null
    $threadClosed = $true
}

[ordered]@{
    replyId        = $reply.id
    url            = $reply.html_url
    threadResolved = $threadClosed
} | ConvertTo-Json
