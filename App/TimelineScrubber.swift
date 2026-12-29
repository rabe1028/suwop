import Foundation

extension Date {
    /// The years of a calendar with eras begin again at one.
    var gregorianYear: Int {
        Calendar(identifier: .gregorian).component(.year, from: self)
    }
}
