#include "recordingtrimtoolbar.h"
#include "../tools/screenshottoolpalettebuttons.h"
#include "antd_icons.h"
#include "snow_shot/presentation/components/icons/snowshoticons.h"
#include "snow_shot/presentation/recordinginputs.h"
#include "snow_shot/presentation/styles/thememanager.h"
#include "widgets/button.h"
#include "widgets/popover.h"
#include "widgets/select.h"
#include <QCoreApplication>
#include <QEvent>
#include <QHideEvent>
#include <QMouseEvent>
#include <QPainter>
#include <QSignalBlocker>
#include <QSlider>
#include <algorithm>
#include <array>

namespace {
using namespace screenshot_action_toolbar;
constexpr int HandleWidth = ControlSize / 2;
constexpr int FormatWidth = 96;
constexpr int SpeedWidth = 72;
constexpr int TrackGap = 4;
constexpr quint32 MaxVolumePercent = 200;
constexpr qreal RailHeight = 4;
constexpr qreal GripWidth = 10;
constexpr qreal GripHeight = 20;
constexpr std::array<quint32, 9> SpeedPercents{25, 50, 75, 100, 125, 150, 175, 200, 300};
constexpr std::array<const char*, 9> SpeedLabels{"0.25", "0.5",  "0.75", "1.0", "1.25",
                                                 "1.5",  "1.75", "2.0",  "3.0"};
QString trimText(const char* text) {
    return QCoreApplication::translate("RecordingTrimToolbar", text);
}
QString timecode(quint64 microseconds) {
    const quint64 milliseconds = microseconds / 1000;
    return QStringLiteral("%1:%2.%3")
        .arg(milliseconds / 60000, 2, 10, QLatin1Char('0'))
        .arg(milliseconds / 1000 % 60, 2, 10, QLatin1Char('0'))
        .arg(milliseconds % 1000, 3, 10, QLatin1Char('0'));
}
class TrimHandle final : public QSlider {
  public:
    explicit TrimHandle(QWidget* parent) : QSlider(Qt::Horizontal, parent) {
        setFocusPolicy(Qt::StrongFocus);
        setCursor(Qt::SizeHorCursor);
        setSingleStep(1);
        setPageStep(10);
    }

  protected:
    void paintEvent(QPaintEvent*) override {}
};
} // namespace

RecordingTrimToolbar::RecordingTrimToolbar(QWidget* parent, QWidget* recordingArea)
    : ScreenshotToolbarPanel(parent) {
    setObjectName(QStringLiteral("screenRecordingTrimToolbar"));
    setFixedSize(sizeHint());
    setAttribute(Qt::WA_TranslucentBackground);
    // The preview owns the clip until it is explicitly left, so it needs its own
    // way back to the region selection instead of relying on the recording
    // toolbar's stop/close controls.
    m_close = new adqt::widgets::AdButton(this);
    m_close->setObjectName(QStringLiteral("screenRecordingTrimClose"));
    m_close->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_close->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_close->setFocusPolicy(Qt::StrongFocus);
    m_close->setReferenceIconSize({IconSize, IconSize});
    m_close->setCursor(Qt::PointingHandCursor);
    m_close->setIconRef(adqt::icons::antd::outlined::Close());
    connect(m_close, &adqt::widgets::AdButton::clicked, this, [this] {
        if (closeRequested)
            closeRequested();
    });
    // Lets the preview drop out of the way without leaving the trim session.
    m_minimize = new adqt::widgets::AdButton(this);
    m_minimize->setObjectName(QStringLiteral("screenRecordingTrimMinimize"));
    m_minimize->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_minimize->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_minimize->setFocusPolicy(Qt::StrongFocus);
    m_minimize->setReferenceIconSize({IconSize, IconSize});
    m_minimize->setCursor(Qt::PointingHandCursor);
    m_minimize->setIconRef(adqt::icons::antd::outlined::Minus());
    connect(m_minimize, &adqt::widgets::AdButton::clicked, this, [this] {
        if (minimizeRequested)
            minimizeRequested();
    });
    m_replay = new adqt::widgets::AdButton(this);
    m_replay->setObjectName(QStringLiteral("screenRecordingReplay"));
    m_replay->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_replay->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_replay->setFocusPolicy(Qt::StrongFocus);
    m_replay->setIconRef(snow_shot::presentation::icons::custom::outlined::RecordingReplay());
    m_replay->setReferenceIconSize({IconSize, IconSize});
    m_replay->setCursor(Qt::PointingHandCursor);
    m_playPause = new adqt::widgets::AdButton(this);
    m_playPause->setObjectName(QStringLiteral("screenRecordingTrimPlayPause"));
    m_playPause->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_playPause->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_playPause->setFocusPolicy(Qt::StrongFocus);
    m_playPause->setReferenceIconSize({IconSize, IconSize});
    m_playPause->setCursor(Qt::PointingHandCursor);
    connect(m_playPause, &adqt::widgets::AdButton::clicked, this, [this] {
        if (playbackToggleRequested)
            playbackToggleRequested();
    });
    // Loop keeps replaying the trimmed range instead of parking on the last
    // frame, which is how reviewers iterate on a take without re-seeking.
    m_loop = new adqt::widgets::AdButton(this);
    m_loop->setObjectName(QStringLiteral("screenRecordingTrimLoop"));
    m_loop->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_loop->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_loop->setFocusPolicy(Qt::StrongFocus);
    m_loop->setReferenceIconSize({IconSize, IconSize});
    m_loop->setCursor(Qt::PointingHandCursor);
    m_loop->setCheckable(true);
    m_loop->setCheckedUsesActiveStyle(true);
    connect(m_loop, &adqt::widgets::AdButton::clicked, this, [this] {
        setLoopEnabled(m_loop->isChecked());
        if (loopChanged)
            loopChanged(m_loopEnabled);
    });
    m_speed = new adqt::widgets::AdSelect(this);
    m_speed->setObjectName(QStringLiteral("screenRecordingTrimSpeed"));
    m_speed->setMode(adqt::widgets::AdSelect::Mode::Single);
    m_speed->setControlSize(adqt::widgets::AdSelect::ControlSize::Middle);
    m_speed->setVariant(adqt::widgets::AdSelect::Variant::Borderless);
    m_speed->setPopupLayerMode(adqt::widgets::AdSelect::PopupLayerMode::QtTool);
    m_speed->setSearchEnabled(false);
    m_speed->setAllowClear(false);
    m_speed->setFocusPolicy(Qt::StrongFocus);
    m_speed->setPopupMatchSelectWidth(false);
    m_speed->setPopupWidth(96);
    adqt::widgets::AdSelect::ComponentTokens speedTokens;
    speedTokens.metrics.horizontalPadding = 5;
    speedTokens.metrics.popupMaxHeight = 9 * ControlSize;
    m_speed->setComponentTokens(speedTokens);
    connect(m_speed, &adqt::widgets::AdSelect::currentValueChanged, this, [this](const QVariant&) {
        if (isEnabled() && speedChanged)
            speedChanged(speedPercent());
    });
    m_format = new adqt::widgets::AdSelect(this);
    m_format->setObjectName(QStringLiteral("screenRecordingTrimFormat"));
    m_format->setVariant(adqt::widgets::AdSelect::Variant::Borderless);
    m_format->setPopupLayerMode(adqt::widgets::AdSelect::PopupLayerMode::QtTool);
    m_format->setSearchEnabled(false);
    m_format->setAllowClear(false);
    m_format->setFocusPolicy(Qt::StrongFocus);
    m_format->hide();
    connect(m_format, &adqt::widgets::AdSelect::currentValueChanged, this,
            [this](const QVariant& value) {
                if (isEnabled() && m_canChooseFormat && formatChanged)
                    formatChanged(value.toString());
            });
    m_volume = new adqt::widgets::AdButton(this);
    m_volume->setObjectName(QStringLiteral("screenRecordingTrimVolume"));
    m_volume->setButtonStyle(adqt::widgets::AdButton::ButtonStyle::Text);
    m_volume->setShape(adqt::widgets::AdButton::Shape::Rounded);
    m_volume->setIconRef(snow_shot::presentation::icons::custom::outlined::RecordingVolume());
    m_volume->setReferenceIconSize({IconSize, IconSize});
    m_volume->setFocusPolicy(Qt::StrongFocus);
    m_volume->setCursor(Qt::PointingHandCursor);
    ScreenshotToolPaletteNumericSliderConfig volumeSlider;
    volumeSlider.label = QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Audio volume");
    volumeSlider.labelContext = "RecordingTrimToolbar";
    volumeSlider.keyboardEnabled = true;
    volumeSlider.additionalEscapeWindow = recordingArea;
    volumeSlider.maximum = MaxVolumePercent;
    volumeSlider.objectName = QStringLiteral("screenRecordingTrimVolumeSlider");
    volumeSlider.readValue = [this] { return m_volumePercent; };
    volumeSlider.tooltipFormatter = [](double value) {
        return trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "%1%")).arg(qRound(value));
    };
    volumeSlider.preview = [this](double value) {
        return !volumePreviewChanged || volumePreviewChanged(static_cast<quint32>(qRound(value)));
    };
    volumeSlider.cancelPreview = [this] {
        if (volumePreviewChanged)
            volumePreviewChanged(std::nullopt);
    };
    volumeSlider.commit = [this](double value) {
        setVolumePercent(static_cast<quint32>(qRound(value)));
        if (volumeChanged)
            volumeChanged(m_volumePercent);
    };
    m_volumePopover = bindScreenshotToolPaletteNumericSlider(m_volume, volumeSlider);
    m_volumePopover->setObjectName(QStringLiteral("screenRecordingTrimVolumePopover"));
    m_first = new TrimHandle(this);
    m_end = new TrimHandle(this);
    m_first->setObjectName(QStringLiteral("screenRecordingTrimStart"));
    m_end->setObjectName(QStringLiteral("screenRecordingTrimEnd"));
    for (auto* handle : {m_first, m_end}) {
        handle->installEventFilter(this);
        connect(handle, &QSlider::valueChanged, this, [this, handle] {
            const QSignalBlocker firstBlock(m_first), endBlock(m_end);
            if (handle == m_first)
                m_first->setValue(std::min(firstFrame(), endFrame() - 1));
            else
                m_end->setValue(std::max(endFrame(), firstFrame() + 1));
            layoutHandles();
            if (rangeChanged)
                rangeChanged(firstFrame(), endFrame(),
                             handle == m_first ? firstFrame() : endFrame() - 1);
        });
    }
    connect(m_replay, &adqt::widgets::AdButton::clicked, this, [this] {
        if (replayRequested)
            replayRequested();
    });
    setTimeline(1, 1, [](int frame) { return static_cast<quint64>(frame); });
    retranslate();
    connect(&snow_shot::presentation::styles::ThemeManager::instance(),
            &snow_shot::presentation::styles::ThemeManager::themeChanged, this, [this] {
                retranslate();
                update();
            });
}

int RecordingTrimToolbar::formatControlsWidth() const {
    return m_canChooseFormat ? FormatWidth + 2 * TrackGap + 1 : 0;
}
void RecordingTrimToolbar::setExportFormat(const QString& format, bool canChoose) {
    m_exportFormat = format;
    m_canChooseFormat = canChoose;
    const QSignalBlocker blocker(m_format);
    m_format->setCurrentValue(format);
    m_format->setVisible(canChoose);
    const bool supportsAudio = snow_shot::presentation::recordingMedia(format) !=
                               snow_shot::presentation::RecordingMedia::Animation;
    if (!supportsAudio)
        m_volumePopover->hide();
    m_volume->setEnabled(supportsAudio);
    setFixedSize(sizeHint());
    layoutHandles();
}
void RecordingTrimToolbar::setVolumePercent(quint32 percent) {
    m_volumePercent = std::min(percent, MaxVolumePercent);
    syncScreenshotToolPaletteNumericSliders(m_volume);
    updateVolumeText();
}
void RecordingTrimToolbar::updateVolumeText() {
    m_volume->setAccessibleDescription(
        trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "%1%")).arg(m_volumePercent));
}
QSize RecordingTrimToolbar::sizeHint() const {
    // 480 is the original width for replay/play pause/speed/volume; the close,
    // minimize and loop buttons add one control slot each, so the trim track
    // keeps its length.
    constexpr int ExtraControlWidth = 3 * (ControlSize + TrackGap);
    return {qRound((480 + ExtraControlWidth + formatControlsWidth()) * m_scale),
            qRound(PanelHeight * m_scale)};
}
void RecordingTrimToolbar::commitControlScale(const adqt::widgets::AdControlScaleContext& context) {
    m_scale = context.logicalScale;
    setPanelScale(m_scale);
    m_close->commitControlScale(context);
    m_minimize->commitControlScale(context);
    m_replay->commitControlScale(context);
    m_playPause->commitControlScale(context);
    m_loop->commitControlScale(context);
    m_speed->commitControlScale(context);
    m_format->commitControlScale(context);
    m_volume->commitControlScale(context);
    m_speed->setPopupWidth(qRound(96 * m_scale));
    setFixedSize(sizeHint());
    layoutHandles();
    retranslate();
}
int RecordingTrimToolbar::firstFrame() const {
    return m_first->value();
}
int RecordingTrimToolbar::endFrame() const {
    return m_end->value();
}
quint32 RecordingTrimToolbar::speedPercent() const {
    return m_speed->currentValue().toUInt();
}
void RecordingTrimToolbar::setSpeedPercent(quint32 percent) {
    if (std::find(SpeedPercents.begin(), SpeedPercents.end(), percent) == SpeedPercents.end())
        return;
    const QSignalBlocker blocker(m_speed);
    m_speed->setCurrentValue(percent);
}
void RecordingTrimToolbar::setTimeline(int frames, quint64 duration,
                                       std::function<quint64(int)> boundary) {
    m_frames = std::max(1, frames);
    m_duration = std::max<quint64>(1, duration);
    m_boundary = std::move(boundary);
    const QSignalBlocker firstBlock(m_first), endBlock(m_end);
    m_first->setRange(0, m_frames - 1);
    m_end->setRange(1, m_frames);
    m_first->setValue(0);
    m_end->setValue(m_frames);
    layoutHandles();
}
void RecordingTrimToolbar::setPosition(quint64 position) {
    if (m_position == position)
        return;
    m_position = std::min(position, m_duration);
    update();
}
void RecordingTrimToolbar::setPlaying(bool playing) {
    if (m_playing == playing)
        return;
    m_playing = playing;
    updatePlaybackControl();
}
void RecordingTrimToolbar::setPlaybackAvailable(bool available) {
    m_playPause->setEnabled(available);
    m_loop->setEnabled(available);
}
void RecordingTrimToolbar::setLoopEnabled(bool enabled) {
    m_loopEnabled = enabled;
    if (m_loop->isChecked() != enabled) {
        const QSignalBlocker blocker(m_loop);
        m_loop->setChecked(enabled);
    }
    updateLoopControl();
}
bool RecordingTrimToolbar::loopEnabled() const {
    return m_loopEnabled;
}
void RecordingTrimToolbar::updateLoopControl() {
    const auto scheme = snow_shot::presentation::styles::generateThemeColorScheme();
    m_loop->setIconRef(adqt::icons::antd::outlined::Retweet(
        m_loopEnabled ? adqt::icons::IconColors::primary(scheme.map.colorPrimary)
                      : adqt::icons::IconColors{}));
    m_loop->setToolTip(trimText(m_loopEnabled
                                    ? QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Loop playback: on")
                                    : QT_TRANSLATE_NOOP("RecordingTrimToolbar",
                                                        "Loop playback: off")));
    m_loop->setAccessibleName(
        trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Loop playback")));
    m_loop->setAccessibleDescription(m_loop->toolTip());
}
void RecordingTrimToolbar::setPreviewMinimized(bool minimized) {
    m_previewMinimized = minimized;
    updateMinimizeControl();
}
void RecordingTrimToolbar::updateMinimizeControl() {
    m_minimize->setIconRef(m_previewMinimized ? adqt::icons::antd::outlined::Expand()
                                              : adqt::icons::antd::outlined::Minus());
    m_minimize->setToolTip(
        trimText(m_previewMinimized ? QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Restore preview")
                                    : QT_TRANSLATE_NOOP("RecordingTrimToolbar",
                                                        "Minimize preview")));
    m_minimize->setAccessibleName(m_minimize->toolTip());
    m_minimize->setAccessibleDescription(m_minimize->toolTip());
}
void RecordingTrimToolbar::updatePlaybackControl() {
    m_playPause->setIconRef(m_playing ? adqt::icons::antd::outlined::PauseCircle()
                                      : adqt::icons::antd::outlined::PlayCircle());
    m_playPause->setToolTip(trimText(m_playing
                                         ? QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Pause")
                                         : QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Play")));
    m_playPause->setAccessibleName(m_playPause->toolTip());
}
QRectF RecordingTrimToolbar::trackRect() const {
    const qreal left = HorizontalMargin + formatControlsWidth() + 6 * ControlSize + SpeedWidth +
                       7 * TrackGap + HandleWidth;
    const qreal right = HorizontalMargin + HandleWidth;
    return {left, (height() / m_scale - RailHeight) / 2.0, width() / m_scale - left - right,
            RailHeight};
}
qreal RecordingTrimToolbar::xForFrame(int frame) const {
    const QRectF track = trackRect();
    return track.left() +
           track.width() * static_cast<qreal>(m_boundary(frame)) / static_cast<qreal>(m_duration);
}
int RecordingTrimToolbar::frameAt(qreal x) const {
    const auto track = trackRect();
    const qreal fraction = std::clamp((x / m_scale - track.left()) / track.width(), 0.0, 1.0);
    const quint64 at = static_cast<quint64>(fraction * static_cast<qreal>(m_duration));
    int low = 0, high = m_frames;
    while (low < high) {
        const int middle = low + (high - low) / 2;
        if (m_boundary(middle) < at)
            low = middle + 1;
        else
            high = middle;
    }
    if (low > 0 && at - m_boundary(low - 1) < m_boundary(low) - at)
        --low;
    return low;
}
void RecordingTrimToolbar::layoutHandles() {
    if (!m_replay)
        return;
    const int controlSize = qRound(ControlSize * m_scale);
    const int top = (height() - controlSize + 1) / 2;
    int x = HorizontalMargin;
    if (m_canChooseFormat) {
        m_format->setGeometry(qRound(x * m_scale), top, qRound(FormatWidth * m_scale), controlSize);
        x += formatControlsWidth();
    }
    const auto place = [&](QWidget* widget, int width) {
        widget->setGeometry(qRound(x * m_scale), top, qRound(width * m_scale), controlSize);
        x += width + TrackGap;
    };
    place(m_close, ControlSize);
    place(m_minimize, ControlSize);
    place(m_replay, ControlSize);
    place(m_playPause, ControlSize);
    place(m_loop, ControlSize);
    place(m_speed, SpeedWidth);
    place(m_volume, ControlSize);
    if (!m_boundary)
        return;
    for (auto* handle : {m_first, m_end}) {
        handle->setGeometry(
            qRound((xForFrame(handle->value()) - (handle == m_first ? HandleWidth : 0)) * m_scale),
            top, qRound(HandleWidth * m_scale), controlSize);
        handle->setToolTip(handle->accessibleName() + QLatin1Char('\n') +
                           timecode(m_boundary(handle->value())));
    }
    update();
}
void RecordingTrimToolbar::resizeEvent(QResizeEvent*) {
    layoutHandles();
}
void RecordingTrimToolbar::retranslate() {
    updatePlaybackControl();
    updateLoopControl();
    m_close->setToolTip(trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Close preview")));
    m_close->setAccessibleName(m_close->toolTip());
    m_close->setAccessibleDescription(m_close->toolTip());
    updateMinimizeControl();
    updateVolumeText();
    const QSignalBlocker formatBlock(m_format);
    QVector<adqt::widgets::AdSelect::Option> formats;
    for (const auto& option : snow_shot::presentation::recordingExportFormats)
        formats.append(
            {option.id.toString(), snow_shot::presentation::recordingFormatLabel(option.id)});
    m_format->setOptions(formats);
    m_format->setCurrentValue(m_exportFormat);
    m_format->setAccessibleName(
        trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Export format")));
    m_format->setToolTip(m_format->accessibleName());
    m_replay->setToolTip(trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Replay")));
    m_replay->setAccessibleName(m_replay->toolTip());
    const quint32 percent = speedPercent() ? speedPercent() : 100;
    const QSignalBlocker speedBlock(m_speed);
    QVector<adqt::widgets::AdSelect::Option> options;
    options.reserve(static_cast<qsizetype>(SpeedPercents.size()));
    for (size_t index = 0; index < SpeedPercents.size(); ++index)
        options.append(
            {SpeedPercents[index], trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "%1x"))
                                       .arg(QString::fromLatin1(SpeedLabels[index]))});
    m_speed->setOptions(options);
    m_speed->setCurrentValue(percent);
    m_speed->setAccessibleName(trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Speed")));
    m_speed->setToolTip(
        trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Playback and export speed")));
    m_speed->setAccessibleDescription(m_speed->toolTip());
    m_first->setAccessibleName(trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Trim start")));
    m_end->setAccessibleName(trimText(QT_TRANSLATE_NOOP("RecordingTrimToolbar", "Trim end")));
    layoutHandles();
}
void RecordingTrimToolbar::changeEvent(QEvent* event) {
    if (event->type() == QEvent::LanguageChange || event->type() == QEvent::PaletteChange)
        retranslate();
    if (event->type() == QEvent::EnabledChange && !isEnabled()) {
        m_dragging = nullptr;
        m_hovered = nullptr;
        m_speed->hidePopup();
        m_format->hidePopup();
        m_volumePopover->hide();
    }
    QWidget::changeEvent(event);
}
void RecordingTrimToolbar::hideEvent(QHideEvent* event) {
    m_speed->hidePopup();
    m_format->hidePopup();
    m_volumePopover->hide();
    ScreenshotToolbarPanel::hideEvent(event);
}
void RecordingTrimToolbar::paintEvent(QPaintEvent* event) {
    ScreenshotToolbarPanel::paintEvent(event);
    QPainter painter(this);
    painter.scale(m_scale, m_scale);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    const auto track = trackRect();
    const auto scheme = snow_shot::presentation::styles::generateThemeColorScheme();
    const auto& colors = scheme.map;
    if (m_canChooseFormat) {
        painter.fillRect(QRectF(HorizontalMargin + FormatWidth + TrackGap, VerticalMargin + 4, 1,
                                ControlSize - 8),
                         colors.colorSplit);
    }
    const bool active = isEnabled() && (m_hovered || m_dragging);
    painter.setBrush(active ? colors.colorFillSecondary : colors.colorFillTertiary);
    painter.drawRoundedRect(track, RailHeight / 2, RailHeight / 2);
    const qreal first = xForFrame(firstFrame()), end = xForFrame(endFrame());
    painter.setBrush(!isEnabled() ? colors.colorFillSecondary
                     : active     ? colors.colorPrimaryBorderHover
                                  : colors.colorPrimaryBorder);
    painter.drawRect(QRectF(first, track.top(), end - first, track.height()));
    const qreal position =
        std::clamp(track.left() + track.width() * static_cast<qreal>(m_position) /
                                      static_cast<qreal>(m_duration),
                   first, end);
    const QColor progressColor = isEnabled() ? colors.colorPrimary : colors.colorTextQuaternary;
    painter.setBrush(progressColor);
    painter.drawRect(QRectF(first, track.top(), position - first, track.height()));
    const qreal center = track.center().y();
    for (auto* handle : {m_first, m_end}) {
        const qreal x = xForFrame(handle->value());
        const bool focused = isEnabled() && (handle->hasFocus() || m_dragging == handle);
        const bool hovered = isEnabled() && m_hovered == handle;
        const QColor border = !isEnabled() ? colors.colorBorderDisabled
                              : focused    ? colors.colorPrimary
                              : hovered    ? colors.colorPrimaryBorderHover
                                           : colors.colorPrimaryBorder;
        const QRectF grip(x + (handle == m_first ? -GripWidth - 1 : 1), center - GripHeight / 2,
                          GripWidth, GripHeight);
        if (focused) {
            QColor outline = colors.colorPrimary;
            outline.setAlphaF(0.2F);
            painter.setPen(Qt::NoPen);
            painter.setBrush(outline);
            painter.drawRoundedRect(grip.adjusted(-3, -3, 3, 3), 6, 6);
        }
        painter.setPen(QPen(border, hovered || focused ? 2.5 : 2));
        painter.setBrush(isEnabled() ? colors.colorBgElevated : colors.colorBgContainer);
        painter.drawRoundedRect(grip, 3, 3);
        painter.setPen(QPen(isEnabled() ? colors.colorPrimary : colors.colorTextQuaternary, 1,
                            Qt::SolidLine, Qt::RoundCap));
        for (qreal offset : {-1.5, 1.5})
            painter.drawLine(QPointF(grip.center().x() + offset, center - 3),
                             QPointF(grip.center().x() + offset, center + 3));
    }
}
void RecordingTrimToolbar::moveHandle(QSlider* handle, const QPointF& position) {
    const int frame = frameAt(position.x() - m_dragOffset);
    handle->setValue(handle == m_first ? std::clamp(frame, 0, endFrame() - 1)
                                       : std::clamp(frame, firstFrame() + 1, m_frames));
}
bool RecordingTrimToolbar::eventFilter(QObject* watched, QEvent* event) {
    auto* handle = qobject_cast<QSlider*>(watched);
    if (!handle || !isEnabled())
        return QWidget::eventFilter(watched, event);
    if (event->type() == QEvent::FocusIn || event->type() == QEvent::FocusOut)
        update();
    if (event->type() == QEvent::Enter || event->type() == QEvent::Leave) {
        m_hovered = event->type() == QEvent::Enter ? handle : nullptr;
        update();
    }
    if (event->type() == QEvent::MouseButtonPress || event->type() == QEvent::MouseMove ||
        event->type() == QEvent::MouseButtonRelease) {
        auto* mouse = static_cast<QMouseEvent*>(event);
        if (event->type() == QEvent::MouseButtonPress && mouse->button() == Qt::LeftButton) {
            m_dragging = handle;
            m_dragOffset =
                mapFromGlobal(mouse->globalPosition()).x() - xForFrame(handle->value()) * m_scale;
            handle->setFocus(Qt::MouseFocusReason);
            if (seekRequested)
                seekRequested(handle == m_first ? firstFrame() : endFrame() - 1);
        }
        if (m_dragging == handle) {
            if (event->type() != QEvent::MouseButtonPress)
                moveHandle(handle, mapFromGlobal(mouse->globalPosition()));
            if (event->type() == QEvent::MouseButtonRelease)
                m_dragging = nullptr;
            return true;
        }
    }
    return QWidget::eventFilter(watched, event);
}
void RecordingTrimToolbar::mousePressEvent(QMouseEvent* event) {
    if (isEnabled() && event->button() == Qt::LeftButton && seekRequested)
        seekRequested(std::clamp(frameAt(event->position().x()), firstFrame(), endFrame() - 1));
}
