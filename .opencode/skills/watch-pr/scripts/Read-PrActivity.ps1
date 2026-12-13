# Read-only snapshot of one pull request for the watch-pr skill: its state, the
# review summaries, the general comments and every inline review thread. Threads
# are paged; screenshots embedded in any body are downloaded to a temp folder so
# the agent can look at them. Prints one JSON object and never writes to GitHub.
[CmdletBinding()]
param(
    # PR number or URL; omitted means the PR of the checked-out branch.
    [string] $PullRequest = ''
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

# --- The pull request itself -------------------------------------------------

$viewArgs = @(
    'pr', 'view', '--json',
    'number,url,title,author,state,headRefName,baseRefName,reviewDecision,mergeable,reviews,comments'
)
if ($PullRequest) { $viewArgs += $PullRequest }
$pull = (Invoke-GhCli @viewArgs) -join "`n" | ConvertFrom-Json

$location = [regex]::Match($pull.url, 'github\.com/(?<owner>[^/]+)/(?<repo>[^/]+)/pull/(?<number>\d+)')
if (-not $location.Success) {
    throw "Cannot read owner, repository and number from $($pull.url)"
}
$owner = $location.Groups['owner'].Value

# --- Inline review threads, paged -------------------------------------------

$threadPageQuery = @'
query ThreadPage($owner: String!, $repo: String!, $number: Int!, $cursor: String) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      reviewThreads(first: 50, after: $cursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          isResolved
          isOutdated
          comments(first: 50) {
            nodes {
              databaseId
              author { login }
              path
              line
              originalLine
              body
              bodyHTML
              createdAt
            }
          }
        }
      }
    }
  }
}
'@

$threadNodes = [System.Collections.Generic.List[object]]::new()
$cursor = $null
do {
    $threadArgs = @(
        'api', 'graphql',
        '-f', "query=$threadPageQuery",
        '-f', "owner=$owner",
        '-f', "repo=$($location.Groups['repo'].Value)",
        '-F', "number=$($pull.number)"
    )
    if ($cursor) { $threadArgs += @('-f', "cursor=$cursor") }

    $page = (Invoke-GhCli @threadArgs) -join "`n" | ConvertFrom-Json
    $connection = $page.data.repository.pullRequest.reviewThreads
    foreach ($node in $connection.nodes) { $threadNodes.Add($node) }

    $cursor = if ($connection.pageInfo.hasNextPage) { $connection.pageInfo.endCursor } else { $null }
} while ($cursor)

# --- Body markup, for the signed image URLs ---------------------------------

$markupQuery = @'
query BodyMarkup($owner: String!, $repo: String!, $number: Int!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      comments(first: 100) { nodes { id bodyHTML } }
      reviews(first: 100) { nodes { id bodyHTML } }
    }
  }
}
'@

$markupArgs = @(
    'api', 'graphql',
    '-f', "query=$markupQuery",
    '-f', "owner=$owner",
    '-f', "repo=$($location.Groups['repo'].Value)",
    '-F', "number=$($pull.number)"
)
$markup = (Invoke-GhCli @markupArgs) -join "`n" | ConvertFrom-Json
$markupById = @{}
foreach ($node in @($markup.data.repository.pullRequest.comments.nodes) + @($markup.data.repository.pullRequest.reviews.nodes)) {
    $markupById[$node.id] = $node.bodyHTML
}

# --- Screenshots -------------------------------------------------------------

# Image tags in bodyHTML carry signed URLs that download without credentials; the
# github.com/user-attachments links in the raw body need a browser session. Files
# are named by a hash of the URL so a re-run reuses them. Videos are ignored.
$screenshotFolder = Join-Path ([System.IO.Path]::GetTempPath()) "hsh-pr-$($pull.number)-shots"

function Save-Screenshots {
    param([string] $Markup)

    if (-not $Markup) { return @() }

    $saved = [System.Collections.Generic.List[string]]::new()
    foreach ($tag in [regex]::Matches($Markup, '<img[^>]+src="(?<url>https://(?:private-user-images|user-images)\.githubusercontent\.com/[^"]+)"')) {
        $url = [System.Net.WebUtility]::HtmlDecode($tag.Groups['url'].Value)
        $extension = [System.IO.Path]::GetExtension(([uri]$url).AbsolutePath)
        if (-not $extension) { $extension = '.img' }

        $hasher = [System.Security.Cryptography.SHA256]::Create()
        try {
            $digest = [System.BitConverter]::ToString($hasher.ComputeHash([System.Text.Encoding]::UTF8.GetBytes($url))).Replace('-', '').ToLowerInvariant()
        }
        finally {
            $hasher.Dispose()
        }
        $target = Join-Path $screenshotFolder ($digest.Substring(0, 16) + $extension)

        if (-not (Test-Path -LiteralPath $target)) {
            New-Item -ItemType Directory -Force -Path $screenshotFolder | Out-Null
            try {
                $download = Invoke-WebRequest -Uri $url -OutFile $target -PassThru
                if (($download.Headers['Content-Type'] | Out-String) -notmatch '^image/') {
                    Remove-Item -LiteralPath $target -ErrorAction SilentlyContinue
                    continue
                }
            }
            catch {
                Remove-Item -LiteralPath $target -ErrorAction SilentlyContinue
                continue
            }
        }
        $saved.Add($target)
    }
    return $saved.ToArray()
}

# --- Compose -----------------------------------------------------------------

function Convert-Review($review, $markupById) {
    [ordered]@{
        id          = $review.id
        by          = $review.author.login
        verdict     = $review.state
        at          = $review.submittedAt
        body        = $review.body
        screenshots = @(Save-Screenshots $markupById[$review.id])
    }
}

function Convert-Comment($comment, $markupById) {
    [ordered]@{
        id          = $comment.id
        by          = $comment.author.login
        at          = $comment.createdAt
        body        = $comment.body
        screenshots = @(Save-Screenshots $markupById[$comment.id])
    }
}

function Convert-Thread($thread) {
    $anchor = $thread.comments.nodes[0]
    [ordered]@{
        id       = $thread.id
        resolved = [bool]$thread.isResolved
        outdated = [bool]$thread.isOutdated
        path     = $anchor.path
        line     = if ($anchor.line) { $anchor.line } else { $anchor.originalLine }
        messages = @($thread.comments.nodes | ForEach-Object {
            [ordered]@{
                id          = $_.databaseId
                by          = $_.author.login
                at          = $_.createdAt
                body        = $_.body
                screenshots = @(Save-Screenshots $_.bodyHTML)
            }
        })
    }
}

$snapshot = [ordered]@{
    fetchedAt   = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    pullRequest = [ordered]@{
        number         = $pull.number
        url            = $pull.url
        title          = $pull.title
        by             = $pull.author.login
        state          = $pull.state
        head           = $pull.headRefName
        base           = $pull.baseRefName
        reviewDecision = $pull.reviewDecision
        mergeable      = $pull.mergeable
    }
    reviews     = @($pull.reviews | ForEach-Object { Convert-Review $_ $markupById })
    comments    = @($pull.comments | ForEach-Object { Convert-Comment $_ $markupById })
    threads     = @($threadNodes | ForEach-Object { Convert-Thread $_ })
}

ConvertTo-Json -InputObject $snapshot -Depth 10
