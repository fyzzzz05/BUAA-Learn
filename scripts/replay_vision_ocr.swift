import Foundation
import ImageIO
import Vision

if CommandLine.arguments.dropFirst().first == "--version" {
    print("BUAA Replay Vision 1 (\(ProcessInfo.processInfo.operatingSystemVersionString))")
    exit(0)
}

let input = FileHandle.standardInput.readDataToEndOfFile()
guard let source = CGImageSourceCreateWithData(input as CFData, nil),
      let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    exit(1)
}

let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.recognitionLanguages = ["zh-Hans", "en-US"]

do {
    try VNImageRequestHandler(cgImage: image).perform([request])
    for observation in request.results ?? [] {
        if let text = observation.topCandidates(1).first?.string {
            print(text)
        }
    }
} catch {
    exit(1)
}
