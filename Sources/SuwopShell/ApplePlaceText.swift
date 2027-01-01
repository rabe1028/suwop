import Foundation

/// MapKit returns written addresses. Its separate prefecture and district fields exist only on the
/// deprecated placemark, so they are taken out of the text here.
struct ApplePlaceText {
    var countryCode: String?
    var country: String?
    var city: String?
    var cityInContext: String?
    var addressLines: [String] = []

    var administrativeArea: String? {
        guard country != nil, let city = city?.filled, let context = cityInContext else { return nil }
        if context.hasSuffix(city) {
            return String(context.dropLast(city.count)).withoutSeparators.filled
        }
        if context.hasPrefix(city) {
            return String(context.dropFirst(city.count)).withoutSeparators.filled
        }
        return nil
    }

    var district: String? {
        guard countryCode == "JP", let context = cityInContext?.filled,
              let place = addressLines.firstIndex(where: { $0.hasPrefix(context) }) else { return nil }
        let ward = String(addressLines[place].dropFirst(context.count)).withoutSeparators
        if let ward = ward.filled {
            return ward
        }
        return addressLines.dropFirst(place + 1).first.flatMap(town)
    }

    var water: String? {
        country == nil ? cityInContext?.filled : nil
    }

    private func town(_ line: String) -> String? {
        guard let number = line.firstIndex(where: \.isWrittenDigit) else { return nil }
        let rest = line[number...].drop(while: \.isWrittenDigit)
        let isBlockNumber = rest.isEmpty || ["丁目", "番", "-", " "].contains { rest.hasPrefix($0) }
        return isBlockNumber ? String(line[..<number]).withoutSeparators.filled : nil
    }
}

extension MapPlace {
    init(_ text: ApplePlaceText) {
        self.init(
            countryCode: text.countryCode,
            country: text.country?.filled,
            administrativeArea: text.administrativeArea,
            city: text.city?.filled,
            district: text.district,
            water: text.water
        )
    }
}

private extension Character {
    /// `isNumber` also accepts the kanji that begin town names such as 六本木.
    var isWrittenDigit: Bool {
        ("0" ... "9").contains(self) || ("０" ... "９").contains(self)
    }
}

private extension String {
    var withoutSeparators: String {
        trimmingCharacters(in: CharacterSet(charactersIn: ",、").union(.whitespaces))
    }

    var filled: String? {
        isEmpty ? nil : self
    }
}
