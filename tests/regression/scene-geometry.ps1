# Verify the visible hit regions, including controls not explicitly listed
# in a scene manifest. Virtual lists intentionally mount offscreen rows.
Add-Type -AssemblyName System.Drawing

function Assert-RuneSceneButtons($Tree, [string]$Name) {
    $clips = @{}
    $buttons = @{}
    $ordinal = [StringComparison]::Ordinal
    foreach ($node in $Tree.elements) {
        if ($node.PSObject.Properties['clips'] -and $node.clips) {
            $x,$y,$w,$h = $node.rect
            $clips[$node.path] = [Drawing.RectangleF]::new($x,$y,$w,$h)
        }
    }
    foreach ($node in $Tree.elements) {
        if ($node.role -ne 'button' -or !$node.focusable -or $node.inert -or
            $node.opacity -le 0 -or $node.layerOpacity -le 0 -or !$node.PSObject.Properties['key']) { continue }
        $key = $node.key
        $x,$y,$w,$h = $node.rect
        if ($w -lt 12 -or $h -lt 12) { throw "$Name button $key has a small hit area ($w x $h)" }
        $rect = [Drawing.RectangleF]::new($x,$y,$w,$h)
        $parent = $node.path
        while (($slash = $parent.LastIndexOf('/')) -ge 0) {
            $parent = $parent.Substring(0,$slash)
            if ($clips.ContainsKey($parent)) {
                $rect = [Drawing.RectangleF]::Intersect($rect, $clips[$parent])
            }
        }
        # A one-point sliver of a scrolled row is not a usable target.
        if ($rect.Width -le 1 -or $rect.Height -le 1) { continue }
        if ($rect.Left -lt -1 -or $rect.Top -lt -1 -or
            $rect.Right -gt ($Tree.viewport[0]+1) -or $rect.Bottom -gt ($Tree.viewport[1]+1)) {
            throw "$Name visible button $key outside viewport ($rect)"
        }
        if ($buttons.ContainsKey($key)) { throw "$Name duplicate visible button $key" }
        $area = $rect.Width * $rect.Height
        foreach ($other in $buttons.Values) {
            if (!$rect.IntersectsWith($other.Rect)) { continue }
            if ($node.path.StartsWith($other.Path+'/', $ordinal) -or
                $other.Path.StartsWith($node.path+'/', $ordinal)) { continue }
            $overlap = [Drawing.RectangleF]::Intersect($rect,$other.Rect)
            if ($overlap.Width * $overlap.Height -gt 0.25 * [math]::Min($area,$other.Area)) {
                throw "$Name overlapping buttons $key and $($other.Key) ($overlap)"
            }
        }
        $buttons[$key] = @{ Key=$key; Path=$node.path; Rect=$rect; Area=$area }
    }
}
