import XCTest

final class ReaderUITests: XCTestCase {
    func testPageTapsSwipesAndEdgeBack() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-continuous", "NO", "-reader.pageTaps", "{}", "-pageEffect", "curl",
                               "-aozora-773-2010-10-31", "first"]
        app.launch()
        let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "こころ、")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 12))
        book.tap()
        let progress = app.buttons["readingProgress"]
        func expectPage(_ page: Int) {
            let predicate = NSPredicate(format: "label BEGINSWITH %@", "\(page) /")
            let visible = expectation(for: predicate, evaluatedWith: progress)
            wait(for: [visible], timeout: 12)
        }
        func point(_ x: CGFloat) -> XCUICoordinate {
            app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5))
        }
        expectPage(1)
        for vertical in [true, false] {
            point(0.5).tap()
            let mode = app.segmentedControls.buttons[vertical ? "縦書き" : "横書き"]
            if !mode.isSelected { mode.tap(); expectPage(1) }
            point(0.5).tap()
            let forward = point(vertical ? 0.85 : 0.15)
            let back = point(vertical ? 0.15 : 0.85)
            // 選択メニューを操作した指を離しても、次のタップまでページは変えない。
            let text = app.coordinate(withNormalizedOffset: CGVector(dx: vertical ? 0.80 : 0.28, dy: 0.20))
            text.press(forDuration: 0.85)
            let copy = app.menuItems.matching(NSPredicate(format: "label IN %@", ["Copy", "コピー"])).firstMatch
            XCTAssertTrue(copy.waitForExistence(timeout: 4))
            XCTAssertGreaterThan(app.menuItems.count, 1)
            copy.tap()
            expectPage(1)
            forward.tap()
            expectPage(2)
            back.press(forDuration: 0.04, thenDragTo: forward, withVelocity: .fast, thenHoldForDuration: 0)
            expectPage(3)
            forward.press(forDuration: 0.04, thenDragTo: back, withVelocity: .fast, thenHoldForDuration: 0)
            expectPage(2)
            back.tap()
            expectPage(1)
        }
        point(0.005).press(forDuration: 0.05, thenDragTo: point(0.91))
        XCTAssertTrue(book.waitForExistence(timeout: 5))
    }

    func testCatalogSearchAndClear() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "こころ、")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 12))
        let search = app.searchFields.firstMatch
        search.tap()
        let query = "zzzqqq"
        search.typeText(query)
        XCTAssertTrue(app.staticTexts["該当する作品がありません"].waitForExistence(timeout: 5))
        search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: query.count))
        XCTAssertTrue(book.waitForExistence(timeout: 5))
    }

    func testPageLockAndCenterScrubbing() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-continuous", "NO"]
        app.launch()
        let title = NSPredicate(format: "label BEGINSWITH %@", "こころ、")
        let book = app.cells.matching(title).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 12))
        book.tap()
        let progress = app.buttons["readingProgress"]
        let loaded = NSPredicate(format: "label CONTAINS '/'")
        let ready = expectation(for: loaded, evaluatedWith: progress)
        wait(for: [ready], timeout: 45)
        let viewport = app.scrollViews["bookViewport"].frame
        XCTAssertEqual(viewport.minX, app.frame.minX, accuracy: 1)
        XCTAssertEqual(viewport.maxX, app.frame.maxX, accuracy: 1)
        let first = progress.label
        let numberFrame = progress.frame
        let clock = app.staticTexts["readingClock"]
        XCTAssertTrue(clock.waitForExistence(timeout: 3))
        XCTAssertEqual(clock.frame.midX, app.frame.midX, accuracy: 2)
        XCTAssertEqual(numberFrame.midX, app.frame.midX, accuracy: 2)
        XCTAssertFalse(app.buttons["表示設定"].exists)
        XCTAssertFalse(app.buttons["次のページ"].exists)
        XCTAssertFalse(app.buttons["前のページ"].exists)
        XCTAssertFalse(app.segmentedControls.buttons["縦書き"].exists)
        let center = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        center.press(forDuration: 0.05, thenDragTo: center.withOffset(CGVector(dx: 0, dy: -120)))
        XCTAssertEqual(progress.label, first)
        center.tap()
        let slider = app.sliders["読書位置"]
        XCTAssertTrue(slider.waitForExistence(timeout: 3))
        XCTAssertTrue(app.buttons["表示設定"].exists)
        XCTAssertFalse(clock.exists)
        XCTAssertEqual(app.scrollViews["bookViewport"].frame, viewport)
        let vertical = app.segmentedControls.buttons["縦書き"].isSelected
        // 縦書きではスライダーの最小値が右にあるので、実際のつまみの位置からドラッグする。
        let value = CGFloat(slider.normalizedSliderPosition)
        let x = vertical ? 1 - value : value
        // 最小値・最大値でもつまみの中心はスライダーの端より内側にある。
        let inset = min(0.5, 14 / max(slider.frame.width, 1))
        let thumb = slider.coordinate(withNormalizedOffset: CGVector(dx: inset + x * (1 - 2 * inset), dy: 0.5))
        let target = slider.coordinate(withNormalizedOffset: CGVector(dx: x < 0.5 ? 0.8 : 0.2, dy: 0.5))
        thumb.press(forDuration: 0.15, thenDragTo: target)
        XCTAssertNotEqual(progress.label, first)
        let destination = progress.label
        progress.tap()
        XCTAssertFalse(slider.exists)
        // 移動先でページ番号の桁数が増えても、次のタップ位置が変わらないようにする。
        XCTAssertEqual(progress.frame, numberFrame)
        XCTAssertTrue(clock.exists)
        XCTAssertFalse(app.buttons["表示設定"].exists)
        XCTAssertEqual(app.scrollViews["bookViewport"].frame, viewport)
        XCTAssertEqual(progress.label, destination)
        center.tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        book.tap()
        let resumed = expectation(for: NSPredicate(format: "label == %@", destination), evaluatedWith: progress)
        wait(for: [resumed], timeout: 45)
    }
}

extension ReaderUITests {
    func testContentsNavigation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-continuous", "NO", "-aozora-773-2010-10-31", "first"]
        app.launch()
        let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "こころ、")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 12))
        book.tap()
        let progress = app.buttons["readingProgress"]
        XCTAssertTrue(progress.waitForExistence(timeout: 40))
        progress.tap()
        let contents = app.buttons["目次、しおり、メモ"]
        let enabled = expectation(for: NSPredicate(format: "exists == true AND enabled == true"), evaluatedWith: contents)
        wait(for: [enabled], timeout: 40)
        contents.tap()
        let chapter = app.cells["heading-3"]
        XCTAssertTrue(chapter.waitForExistence(timeout: 5))
        chapter.tap()
        let moved = expectation(for: NSPredicate(format: "NOT (label BEGINSWITH '1 /') AND label CONTAINS '/'"), evaluatedWith: progress)
        wait(for: [moved], timeout: 10)
        contents.tap()
        XCTAssertTrue(chapter.waitForExistence(timeout: 5))
        XCTAssertTrue(chapter.isSelected)
    }
}

extension ReaderUITests {
    func testSelectionTurnsPage() { verifyEdgeSelection(paged: true) }

    func testSelectionScrolls() { verifyEdgeSelection(paged: false) }

    private func verifyEdgeSelection(paged: Bool) {
        continueAfterFailure = false
        let app = XCUIApplication()
        for vertical in [true, false] {
            let mode = vertical ? "vertical-rl" : "horizontal-tb"
            // 短編なら画面の半分をスクロールするだけでも進捗のパーセント表示が変わる。
            let bookmark = paged ? "-aozora-773-2010-10-31" : "-aozora-127-2022-07-16"
            let title = paged ? "こころ、" : "羅生門、"
            app.launchArguments = ["-continuous", paged ? "NO" : "YES", bookmark, "first",
                                   "-style.current", "{\"writing-mode\"=\"\(mode)\";}"]
            app.launch()
            let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", title)).firstMatch
            XCTAssertTrue(book.waitForExistence(timeout: 12))
            book.tap()
            let progress = app.buttons["readingProgress"]
            let ready = expectation(for: NSPredicate(format: "label BEGINSWITH %@", paged ? "1 /" : "0%"), evaluatedWith: progress)
            wait(for: [ready], timeout: 18)
            func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
                app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
            }
            let copy = app.menuItems.matching(NSPredicate(format: "label IN %@", ["Copy", "コピー"])).firstMatch
            if paged {
                point(vertical ? 0.693 : 0.353, vertical ? 0.251 : 0.273).press(forDuration: 0.83)
                XCTAssertTrue(copy.waitForExistence(timeout: 4))
                // 選ばれる語とつまみの位置は画面の寸法で変わるため、表示されたつまみそのものを引く。
                // UIKit は選択の終わり側のつまみに、縦書きと横書きで別の名前を付ける。
                let handle = app.otherElements["com.apple.text.grabber.\(vertical ? "bottom" : "trailing")"]
                XCTAssertTrue(handle.waitForExistence(timeout: 4))
                handle.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                    .press(forDuration: 0.17, thenDragTo: point(vertical ? 0.02 : 0.98, 0.55),
                           withVelocity: .slow, thenHoldForDuration: 0.72)
            } else {
                let edge = vertical ? point(0.02, 0.55) : point(0.55, 0.94)
                point(0.55, 0.4).press(forDuration: 0.85, thenDragTo: edge,
                                      withVelocity: .slow, thenHoldForDuration: 1.35)
            }
            XCTAssertTrue(copy.waitForExistence(timeout: 4))
            let stop = progress.label
            XCTAssertTrue(paged ? stop.hasPrefix("2 /") : stop != "0%", stop)
            copy.tap()
            XCTAssertEqual(progress.label, stop)
            if paged {
                point(0.5, 0.5).press(forDuration: 0.85, thenDragTo: point(vertical ? 0.98 : 0.02, 0.45),
                                      withVelocity: .slow, thenHoldForDuration: 0.72)
                XCTAssertTrue(copy.waitForExistence(timeout: 4))
                XCTAssertTrue(progress.label.hasPrefix("1 /"), progress.label)
                copy.tap()
            }
            app.terminate()
        }
    }
}

extension ReaderUITests {
    func testDeveloperMenuComparison() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-continuous", "NO"]
        app.launch()
        let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "羅生門、")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 15))
        book.tap()
        let progress = app.buttons["readingProgress"]
        XCTAssertTrue(progress.waitForExistence(timeout: 25))
        progress.tap()
        let menu = app.buttons["開発者メニュー"]
        let available = expectation(for: NSPredicate(format: "enabled == YES"), evaluatedWith: menu)
        wait(for: [available], timeout: 25)
        let start = progress.label
        menu.tap()
        let metal = app.segmentedControls.buttons["Metal"]
        let ready = expectation(for: NSPredicate(format: "exists == true AND enabled == true"), evaluatedWith: metal)
        wait(for: [ready], timeout: 10)
        metal.tap()
        let fast = app.segmentedControls.buttons["超高速"]
        fast.tap()
        XCTAssertTrue(fast.isSelected)
        app.buttons["compareRenderers"].tap()
        XCTAssertTrue(app.buttons["中止"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.cells["result-1"].waitForExistence(timeout: 30))
        XCTAssertTrue(app.cells["result-0"].exists)
        XCTAssertTrue(metal.isSelected)
        app.buttons["完了"].tap()
        XCTAssertEqual(progress.label, start)
    }
}

extension ReaderUITests {
    func testSearchJumpAndReturn() {
        continueAfterFailure = false
        let app = XCUIApplication()
        for vertical in [true, false] {
            for paged in [true, false] {
                let mode = vertical ? "vertical-rl" : "horizontal-tb"
                app.launchArguments = ["-continuous", paged ? "NO" : "YES", "-aozora-773-2010-10-31", "first",
                                       "-style.current", "{\"writing-mode\"=\"\(mode)\";}"]
                app.launch()
                let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "こころ、")).firstMatch
                XCTAssertTrue(book.waitForExistence(timeout: 12))
                book.tap()
                let progress = app.buttons["readingProgress"]
                let ready = expectation(for: NSPredicate(format: "label BEGINSWITH %@", paged ? "1 /" : "0%"), evaluatedWith: progress)
                wait(for: [ready], timeout: 40)
                let start = progress.label
                progress.tap()
                app.buttons["本文を検索"].tap()
                let field = app.searchFields["bookSearch"]
                XCTAssertTrue(field.waitForExistence(timeout: 5))
                field.typeText("zzz")
                XCTAssertTrue(app.staticTexts["見つかりませんでした"].waitForExistence(timeout: 20))
                field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 3) + "k")
                let match = app.cells["match-2"]
                XCTAssertTrue(match.waitForExistence(timeout: 20))
                attach("search-\(mode)-\(paged)")
                match.tap()
                let status = app.staticTexts["searchStatus"]
                XCTAssertTrue(status.waitForExistence(timeout: 5))
                XCTAssertEqual(status.label, "411件中3件目")
                XCTAssertNotEqual(progress.label, start)
                attach("found-\(mode)-\(paged)")
                app.buttons["次の結果"].tap()
                XCTAssertEqual(status.label, "411件中4件目")
                // 画面の向きが変わって組み直しても、結果の移動を続けられる。
                let portrait = progress.label
                XCUIDevice.shared.orientation = .landscapeLeft
                let turned = expectation(for: NSPredicate(format: "label != %@ AND label != ''", portrait), evaluatedWith: progress)
                wait(for: [turned], timeout: 40)
                XCTAssertEqual(status.label, "411件中4件目")
                attach("landscape-\(mode)-\(paged)")
                XCUIDevice.shared.orientation = .portrait
                let restored = expectation(for: NSPredicate(format: "label == %@", portrait), evaluatedWith: progress)
                wait(for: [restored], timeout: 40)
                app.buttons["検索前の位置に戻る"].tap()
                XCTAssertFalse(status.exists)
                XCTAssertEqual(progress.label, start)
                app.terminate()
            }
        }
    }

    func testBookmarksAndNotes() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let progress = app.buttons["readingProgress"]
        let contents = app.buttons["目次、しおり、メモ"]
        let rows = app.cells.matching(NSPredicate(format: "identifier BEGINSWITH 'annotation-'"))
        func open(vertical: Bool, paged: Bool) {
            app.terminate()
            app.launchArguments = ["-continuous", paged ? "NO" : "YES", "-aozora-127-2022-07-16", "first",
                                   "-style.current", "{\"writing-mode\"=\"\(vertical ? "vertical-rl" : "horizontal-tb")\";}"]
            app.launch()
            let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "羅生門、")).firstMatch
            XCTAssertTrue(book.waitForExistence(timeout: 12))
            book.tap()
            let ready = expectation(for: NSPredicate(format: "label BEGINSWITH %@", paged ? "1 /" : "0%"), evaluatedWith: progress)
            wait(for: [ready], timeout: 40)
        }
        func show(_ tab: String) {
            if !contents.isHittable { progress.tap() }
            contents.tap()
            XCTAssertTrue(app.segmentedControls.buttons[tab].waitForExistence(timeout: 5))
            app.segmentedControls.buttons[tab].tap()
        }
        func removeAll() {
            for tab in ["しおり", "メモ"] {
                app.segmentedControls.buttons[tab].tap()
                while rows.firstMatch.waitForExistence(timeout: 1) {
                    let count = rows.count
                    rows.firstMatch.swipeLeft()
                    app.buttons["削除"].firstMatch.tap()
                    let confirm = app.alerts.buttons["削除"]
                    if confirm.waitForExistence(timeout: 1) { confirm.tap() }
                    let removed = expectation(for: NSPredicate(format: "count < %d", count), evaluatedWith: rows)
                    wait(for: [removed], timeout: 5)
                }
            }
        }
        func select(_ x: CGFloat, _ y: CGFloat, _ action: String) {
            app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)).press(forDuration: 0.9)
            let item = app.menuItems[action]
            XCTAssertTrue(item.waitForExistence(timeout: 5), action)
            item.tap()
        }

        // キーボードに合わせて編集画面が動いている間に押すと外れるので、位置が落ち着くまで待つ。
        func save() {
            let button = app.buttons["保存"]
            var frame = CGRect.null
            for _ in 0..<20 where frame != button.frame {
                frame = button.frame
                Thread.sleep(forTimeInterval: 0.5)
            }
            button.tap()
            XCTAssertTrue(app.textViews["noteText"].waitForNonExistence(timeout: 5))
        }

        open(vertical: true, paged: true)
        show("しおり")
        removeAll()
        app.buttons.matching(NSPredicate(format: "label IN[c] %@", ["close", "閉じる"])).firstMatch.tap()
        progress.tap()
        app.buttons["しおりを付ける"].tap()
        XCTAssertTrue(app.buttons["しおりを外す"].waitForExistence(timeout: 10))
        select(0.6, 0.4, "メモ")
        let field = app.textViews["noteText"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText("first note")
        attach("note-editor")
        save()
        select(0.3, 0.5, "マーカー")
        attach("annotations-vertical-paged")
        let count = progress.label
        XCUIDevice.shared.orientation = .landscapeLeft
        let turned = expectation(for: NSPredicate(format: "label != %@ AND label != ''", count), evaluatedWith: progress)
        wait(for: [turned], timeout: 20)
        XCTAssertTrue(app.buttons["しおりを外す"].exists)
        attach("annotations-landscape")
        XCUIDevice.shared.orientation = .portrait
        let restored = expectation(for: NSPredicate(format: "label == %@", count), evaluatedWith: progress)
        wait(for: [restored], timeout: 20)
        app.swipeRight()
        XCTAssertTrue(app.buttons["しおりを付ける"].waitForExistence(timeout: 5))

        // 起動し直し、組み方向と送り方を変えても同じ本文に付いている。
        open(vertical: false, paged: false)
        show("しおり")
        XCTAssertEqual(rows.count, 1)
        attach("list-bookmarks")
        app.segmentedControls.buttons["メモ"].tap()
        XCTAssertEqual(rows.count, 2)
        attach("list-notes")
        rows.containing(NSPredicate(format: "label CONTAINS 'first note'")).firstMatch.tap()
        XCTAssertTrue(app.segmentedControls.buttons["メモ"].waitForNonExistence(timeout: 5))
        attach("annotations-horizontal-continuous")
        show("メモ")
        let row = rows.containing(NSPredicate(format: "label CONTAINS 'first note'")).firstMatch
        row.buttons["メモを編集"].tap()
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.typeText(" edited")
        save()
        XCTAssertTrue(rows.containing(NSPredicate(format: "label CONTAINS 'edited'")).firstMatch.waitForExistence(timeout: 5))
        app.segmentedControls.buttons["しおり"].tap()
        rows.firstMatch.tap()
        progress.tap()
        XCTAssertTrue(app.buttons["しおりを外す"].waitForExistence(timeout: 5))
        app.buttons["しおりを外す"].tap()
        XCTAssertTrue(app.buttons["しおりを付ける"].waitForExistence(timeout: 5))
        show("メモ")
        removeAll()
        app.terminate()
    }

    private func attach(_ name: String) {
        let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}

extension ReaderUITests {
    func testSpreadOnWideScreen() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "見開きは大きな画面だけで使う")
        continueAfterFailure = false
        let device = XCUIDevice.shared
        defer { device.orientation = .portrait }
        let app = XCUIApplication()
        for vertical in [true, false] {
            device.orientation = .landscapeLeft
            let mode = vertical ? "vertical-rl" : "horizontal-tb"
            app.launchArguments = ["-continuous", "NO", "-reader.pageTaps", "{}", "-pageEffect", vertical ? "curl" : "slide",
                                   "-aozora-773-2010-10-31", "first", "-style.current", "{\"writing-mode\"=\"\(mode)\";}"]
            app.launch()
            let book = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "こころ、")).firstMatch
            XCTAssertTrue(book.waitForExistence(timeout: 12))
            book.tap()
            let progress = app.buttons["readingProgress"]
            func expect(_ prefix: String) {
                let shown = expectation(for: NSPredicate(format: "label BEGINSWITH %@", prefix), evaluatedWith: progress)
                wait(for: [shown], timeout: 40)
            }
            func point(_ x: CGFloat, _ y: CGFloat = 0.5) -> XCUICoordinate {
                app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
            }
            expect("1–2 /")
            attach("spread-\(mode)")
            let forward = point(vertical ? 0.85 : 0.15), back = point(vertical ? 0.15 : 0.85)
            forward.tap()
            expect("3–4 /")
            back.press(forDuration: 0.04, thenDragTo: forward, withVelocity: .fast, thenHoldForDuration: 0)
            expect("5–6 /")
            back.tap()
            expect("3–4 /")
            // 最初のページから綴じ目を越えて選び、端で待つと次の見開きへ進む。
            let copy = app.menuItems.matching(NSPredicate(format: "label IN %@", ["Copy", "コピー"])).firstMatch
            point(vertical ? 0.7 : 0.3, 0.4).press(forDuration: 0.85, thenDragTo: point(vertical ? 0.3 : 0.7, 0.5),
                                                 withVelocity: .slow, thenHoldForDuration: 0.3)
            XCTAssertTrue(copy.waitForExistence(timeout: 4))
            attach("spread-selection-\(mode)")
            copy.tap()
            expect("3–4 /")
            point(0.5, 0.4).press(forDuration: 0.85, thenDragTo: point(vertical ? 0.01 : 0.99, 0.5),
                                  withVelocity: .slow, thenHoldForDuration: 0.72)
            expect("5–6 /")
            XCTAssertTrue(copy.waitForExistence(timeout: 4))
            copy.tap()
            // 二回回転しても、見開きの後のページで始まる章から前のページへ戻らない。
            progress.tap()
            app.buttons["目次、しおり、メモ"].tap()
            let chapter = app.cells["heading-9"]
            XCTAssertTrue(chapter.waitForExistence(timeout: 5))
            chapter.tap()
            expectNot(progress, "5–6 /")
            let wide = progress.label
            attach("spread-heading-\(mode)")
            var narrow: String?
            for _ in 0..<2 {
                device.orientation = .portrait
                expectNot(progress, wide)
                XCTAssertFalse(progress.label.contains("–"))
                if let narrow { XCTAssertEqual(progress.label, narrow) } else { attach("portrait-\(mode)") }
                narrow = progress.label
                device.orientation = .landscapeLeft
                let restored = expectation(for: NSPredicate(format: "label == %@", wide), evaluatedWith: progress)
                wait(for: [restored], timeout: 40)
            }
            // 設定を単ページにすると、同じ章のまま横向きでも一枚になる。
            app.buttons["表示設定"].tap()
            app.segmentedControls.buttons["操作"].tap()
            let columns = app.segmentedControls["pageColumns"]
            XCTAssertTrue(columns.waitForExistence(timeout: 5))
            attach("spread-setting-\(mode)")
            columns.buttons["単ページ"].tap()
            app.buttons["適用"].tap()
            expectNot(progress, wide)
            XCTAssertFalse(progress.label.contains("–"))
            attach("single-\(mode)")
            app.buttons["表示設定"].tap()
            app.segmentedControls.buttons["操作"].tap()
            app.buttons["初期値に戻す"].tap()
            app.buttons["適用"].tap()
            app.terminate()
        }
    }

    private func expectNot(_ progress: XCUIElement, _ old: String) {
        let changed = expectation(for: NSPredicate(format: "NOT (label BEGINSWITH %@) AND label CONTAINS '/'", old),
                                  evaluatedWith: progress)
        wait(for: [changed], timeout: 40)
    }
}
