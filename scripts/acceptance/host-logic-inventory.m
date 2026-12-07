#import <Foundation/Foundation.h>
#import <XCTest/XCTest.h>
#include <stdio.h>

static void printTestNames(XCTest *test) {
    if ([test isKindOfClass:[XCTestSuite class]]) {
        for (XCTest *child in [(XCTestSuite *)test tests]) {
            printTestNames(child);
        }
    } else {
        puts(test.name.UTF8String);
    }
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 2) {
            return 2;
        }
        NSBundle *bundle = [NSBundle bundleWithPath:[NSString stringWithUTF8String:argv[1]]];
        NSError *error = nil;
        if (![bundle loadAndReturnError:&error]) {
            fprintf(stderr, "Cannot load the native XCTest bundle: %s\n",
                    error ? error.localizedDescription.UTF8String : "invalid bundle path");
            return 1;
        }
        printTestNames(XCTestSuite.defaultTestSuite);
        return 0;
    }
}
