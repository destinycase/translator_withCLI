# PDF를 PC에 설치된 Word로 열어 Word 문서로 저장한다 (doc.rs가 부른다. 경로는 환경 변수로 받는다)
$ErrorActionPreference = 'Stop'
try { $word = New-Object -ComObject Word.Application } catch { exit 3 }
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    # 멈췄을 때 이 Word만 끌 수 있게 창 번호를 알린다
    [void]$word.Documents.Add()
    [Console]::Out.WriteLine($word.ActiveWindow.Hwnd)
    [Console]::Out.Flush()
    # 확인 창 없이, 읽기 전용, 최근 문서에 남기지 않음. 암호가 걸린 파일은 묻지 않고 실패하게 한다
    $doc = $word.Documents.Open($env:TW_PDF, $false, $true, $false, 'x')
    $doc.SaveAs2($env:TW_DOCX, 16)
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 4
} finally {
    # 저장하지 않고 끈다 (빈 문서는 Word가 스스로 닫기도 해서 따로 닫지 않는다)
    try { $word.Quit([ref]0) } catch {}
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($word)
}
