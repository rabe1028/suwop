import SuwopShell
import SwiftUI

#if os(iOS)
    /// Swipes between photos. UIKit keeps the pages and the pictures they enlarge from competing for a drag.
    struct ViewerPager<Page: View>: UIViewControllerRepresentable {
        let photos: ViewerPhotos
        let shown: PhotoTile
        /// The system asks for a neighbour once, so a change here asks it again.
        let neighbours: ViewerPhotos.Neighbours
        @ViewBuilder let page: (PhotoTile) -> Page

        func makeCoordinator() -> ViewerPagerCoordinator<Page> {
            ViewerPagerCoordinator(self)
        }

        func makeUIViewController(context: Context) -> UIPageViewController {
            let pager = UIPageViewController(
                transitionStyle: .scroll,
                navigationOrientation: .horizontal,
                options: [.interPageSpacing: 20]
            )
            pager.view.backgroundColor = .clear
            pager.delegate = context.coordinator
            return pager
        }

        func updateUIViewController(_ pager: UIPageViewController, context: Context) {
            context.coordinator.update(self, in: pager)
        }
    }

    @MainActor final class ViewerPageController<Page: View>: UIHostingController<Page> {
        let tile: PhotoTile
        var index: Int?

        init(_ tile: PhotoTile, index: Int?, page: Page) {
            self.tile = tile
            self.index = index
            super.init(rootView: page)
            view.backgroundColor = .clear
            safeAreaRegions = []
        }

        @available(*, unavailable)
        dynamic required init?(coder _: NSCoder) {
            nil
        }
    }

    typealias ViewerPageTurning = UIPageViewControllerDataSource & UIPageViewControllerDelegate

    @MainActor final class ViewerPagerCoordinator<Page: View>: NSObject, ViewerPageTurning {
        private var pager: ViewerPager<Page>
        private var neighbours: ViewerPhotos.Neighbours?
        private var turning = false

        init(_ pager: ViewerPager<Page>) {
            self.pager = pager
        }

        func update(_ next: ViewerPager<Page>, in controller: UIPageViewController) {
            pager = next
            guard !turning else { return }
            let current = controller.viewControllers?.first as? ViewerPageController<Page>
            if let current, current.tile.id == next.shown.id {
                current.index = next.neighbours.index
                current.rootView = next.page(next.shown)
            } else {
                let page = ViewerPageController(
                    next.shown, index: next.neighbours.index, page: next.page(next.shown)
                )
                controller.setViewControllers([page], direction: .forward, animated: false)
            }
            if neighbours != next.neighbours {
                neighbours = next.neighbours
                controller.dataSource = nil
                controller.dataSource = self
            }
        }

        private func neighbour(of page: UIViewController, step: Int) -> UIViewController? {
            guard let index = (page as? ViewerPageController<Page>)?.index,
                  let tile = pager.photos.neighbour(step, of: index) else { return nil }
            return ViewerPageController(tile, index: index + step, page: pager.page(tile))
        }

        func pageViewController(
            _: UIPageViewController, viewControllerBefore page: UIViewController
        ) -> UIViewController? {
            neighbour(of: page, step: -1)
        }

        func pageViewController(
            _: UIPageViewController, viewControllerAfter page: UIViewController
        ) -> UIViewController? {
            neighbour(of: page, step: 1)
        }

        func pageViewController(_: UIPageViewController, willTransitionTo _: [UIViewController]) {
            turning = true
        }

        func pageViewController(
            _ controller: UIPageViewController,
            didFinishAnimating _: Bool,
            previousViewControllers _: [UIViewController],
            transitionCompleted completed: Bool
        ) {
            turning = false
            let page = controller.viewControllers?.first as? ViewerPageController<Page>
            if completed, let page, let index = page.index {
                pager.photos.turned(to: page.tile, at: index)
            } else {
                update(pager, in: controller)
            }
        }
    }
#else
    struct ViewerPager<Page: View>: View {
        let photos: ViewerPhotos
        let shown: PhotoTile
        let neighbours: ViewerPhotos.Neighbours
        @ViewBuilder let page: (PhotoTile) -> Page

        var body: some View {
            page(shown).id(shown.id)
        }
    }
#endif
